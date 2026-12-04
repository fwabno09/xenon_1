// --- Typing on the slide ---------------------------------------------------
//
// One session at a time: `typing` names the shape being typed in, the text
// model the engine last reported for it, and what the field holds now. When
// the typing pauses, the difference between those two is turned into ops --
// `set_run_text` for the runs that changed, `insert_paragraph` /
// `delete_paragraph` for lines added or removed -- and posted as ONE
// transaction, so a paragraph split is applied whole or not at all.
//
// The engine's model is re-read before every commit rather than tracked, so
// the ops are always computed against what the document really holds.
//
// While a session is open the field covers the shape's text and shows it
// dressed as the engine reports it; the commits go to the engine without
// the slide being drawn again, and it is drawn once, when the typing ends.
// ---------------------------------------------------------------------------
let typing = null;
/// The session of typing in a table, one cell at a time (`table-cells.js`).
/// Never open at the same time as `typing`: starting either ends the other.
let cellTyping = null;
/// The typeface chosen for a shape in this session: what a new line in
/// that box is given when the line above it reports no font of its own.
const faceOf = new Map();
/// Where a shape's text sits in its box ("top" or "middle"), for the shapes
/// this session drew or set: what the typing field goes by until the
/// engine has been asked about the shape (`textAnchorOf`).
const anchorOf = new Map();

/// Where the text of shape `id` sits in its box -- "top", "middle" or
/// "bottom" -- so the typing field can put its text in the same place:
/// the engine's own answer (`text_boxes`), which covers what the box
/// inherits from its layout, or else what this session set.
function textAnchorOf(id) {
  const s = slideShapes.find((x) => x.id === id);
  const said = s && s.box ? { t: "top", ctr: "middle", b: "bottom" }[s.box.anchor] : null;
  return said || anchorOf.get(id) || null;
}

/// Forget what this session remembered about shapes. An object id names a
/// place in a document, not a shape for all time: the first shape of
/// another deck has the same id as the first shape of this one, and a new
/// shape can take the id of one that was deleted. So the notes go when the
/// deck changes, and a shape's own go when it does.
function forgetShapeNotes(id) {
  if (id === undefined) {
    faceOf.clear();
    anchorOf.clear();
    lastLineHex = null;
    lastBgHex = null;
    return;
  }
  faceOf.delete(id);
  anchorOf.delete(id);
}
/// Colours the model does not report, remembered so the bars under the
/// outline, highlight and background buttons show what was last chosen.
let lastLineHex = null;
let lastHlHex = "FFE94A";
let lastBgHex = null;

const ECMA_ALIGN = { l: "left", ctr: "center", r: "right", just: "justify" };

async function fetchTextModel(id) {
  try {
    const res = await fetch("/api/model?q=" + encodeURIComponent(JSON.stringify({ kind: "text", object_id: id })));
    if (!res.ok) return null;
    return JSON.parse(await res.text());
  } catch (e) {
    return null;
  }
}

/// A text model as the field shows it: one line per paragraph.
function modelText(model) {
  return (model.paragraphs || []).map((p) => (p.runs || []).map((r) => r.text).join("")).join("\n");
}

function firstRunOf(model) {
  for (const p of (model && model.paragraphs) || []) {
    for (const r of p.runs || []) return r;
  }
  return null;
}

/// What text typed into the empty box `id` will look like, as a run of
/// the text model would say it: the engine's answer (`text_boxes`). A
/// run with no look of its own for a box that has text or is not known.
function emptyBoxRun(id) {
  const s = slideShapes.find((x) => x.id === id);
  const look = s && s.box ? s.box.typed : null;
  if (!look) return { props: {} };
  return { props: { sz_centipt: look.sz_centipt, color: { srgb: look.color } }, typeface: look.typeface };
}

function refocusTyping() {
  if (!typing) return;
  $("typeBox").focus();
  // A pending piece waiting for its first letter is where the caret was.
  const open = emptyPendSpan();
  if (open) caretInto(open);
  else setTypeSel(typing.sel[0], typing.sel[1]);
}

/// The runs and paragraphs of `model` that characters `from`..`to` of its
/// text touch. With nothing selected (`from === to`) it is the run the
/// caret is in -- the one typing would continue -- and its paragraph.
function textRange(model, from, to) {
  const out = { runs: [], paras: [] };
  let at = 0;
  for (const p of model.paragraphs || []) {
    const start = at;
    let pos = at;
    const mine = [];
    for (const r of p.runs || []) {
      const s = pos;
      pos += r.text.length;
      const hit = to > from
        ? s < to && pos > from
        : (from > s && from <= pos) || (from === start && mine.length === 0 && s === start);
      if (hit) mine.push(r);
    }
    at = pos + 1;
    if (to > from ? from <= pos && to > start : from >= start && from <= pos) {
      out.paras.push(p);
      out.runs.push(...mine);
    }
  }
  return out;
}

/// Relative luminance of "RRGGBB", 0 (black) to 1 (white).
function hexLuma(hex) {
  const n = parseInt(hex, 16);
  if (!Number.isFinite(n)) return 0;
  return (0.2126 * ((n >> 16) & 255) + 0.7152 * ((n >> 8) & 255) + 0.0722 * (n & 255)) / 255;
}

