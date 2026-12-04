/// Read the shapes of the slide being shown: which there are, where each
/// one is, and what it is.
///
/// One request (`/api/shapes`), answered by the engine with its own
/// "slide" view, the "shape" view of every shape on the slide, what it
/// knows of each text box (`text_boxes`: where the text sits in it, and
/// what text typed into an empty one will look like), and what it knows
/// of each table (`tables`: its grid and its cells). This
/// runs after every edit, and it used to be one request for the slide and
/// one more for each shape on it, four at a time: on a full slide the
/// selection waited on dozens of round trips before it could be drawn
/// where the shape now was.
async function loadShapes() {
  // Read whenever a deck is open, not only with the panel up: picking a
  // shape on the slide is how the format bar knows what to offer.
  if (slideCount === 0) return;
  const seq = ++shapeSeq;
  const slide = current;
  $("shapeNote").textContent = "";

  let flat;
  try {
    const res = await fetch("/api/shapes?n=" + slide);
    const body = await res.text();
    if (seq !== shapeSeq) return;
    if (!res.ok) {
      $("shapeList").replaceChildren(textNode("div", "hint warn", body));
      return;
    }
    const answer = JSON.parse(body);
    const boxes = answer.text_boxes || {};
    flat = (answer.shapes || []).map((row) => shapeRowOf(row, boxes));
    // What the engine says of each table: its grid, and what each cell
    // holds and looks like (`table-cells.js`).
    const tables = answer.tables || {};
    for (const s of flat) s.table = tables[s.id] || null;
    noteSlideView(slide, answer.slide);
  } catch (e) {
    if (seq !== shapeSeq) return;
    $("shapeList").replaceChildren(textNode("div", "hint warn", "model query failed: " + e));
    return;
  }

  slideShapes = flat;
  shapesAsked = true;
  paintShapeList();
  paintOverlay();
  // The spelling and grammar lines are read after the shapes and are not
  // waited for: nothing that follows an edit depends on them.
  loadProof();
  // Awaited, so `postEdit` really has settled when it returns. Firing this
  // and returning left a window in which the transaction had been applied,
  // the dirty flag cleared, and the run boxes still showing the pre-edit
  // text -- a transient, but one that reads as "the edit did not take".
  for (const id of [...picked]) {
    if (!flat.some((s) => s.id === id)) picked.delete(id);
  }
  if (selectedId && !flat.some((s) => s.id === selectedId)) {
    // The one the bar described is gone; another picked shape takes over.
    const next = [...picked].pop();
    if (next) await selectShape(next, true);
    else clearSelection();
  } else if (selectedId) await selectShape(selectedId, true);
}

/// One entry of the engine's answer as the page keeps a shape: its id,
/// its element name, how deep in groups it sits, and the engine's "shape"
/// view of it -- or, for a shape that view refuses, the refusal. `box` is
/// its entry in `boxes`, the engine's `text_boxes`: null for a shape that
/// holds no text.
function shapeRowOf(row, boxes) {
  const s = { id: row.object_id, kind: row.node_kind, depth: row.depth, box: boxes[row.object_id] || null };
  if (row.shape) {
    s.info = row.shape;
    s.readable = true;
  } else {
    s.readable = false;
    s.why = row.refused ? JSON.stringify(row.refused) : "the engine declined to describe this shape";
  }
  return s;
}

/// The engine reports a node's XML element name; the panel shows the
/// word a person would use for it.
const KIND_LABELS = {
  sp: "Shape", pic: "Picture", cxnSp: "Connector", grpSp: "Group",
  graphicFrame: "Frame", contentPart: "Ink",
};
function kindLabel(kind) { return KIND_LABELS[kind] || kind; }

/// What a person would call shape `s`: not the name the file gives it
/// ("Google Shape;57;p15"), which is nobody's word for anything.
function plainName(s) {
  const frame = s.info && s.info.frame;
  if (frame === "table") return "Table";
  if (frame === "chart") return "Chart";
  if (frame === "diagram") return "Diagram";
  if (s.kind === "pic") return "Picture";
  if (s.kind === "grpSp") return "Group";
  if (s.kind === "graphicFrame") return "Object";
  const preset = s.info && s.info.geometry ? s.info.geometry.preset : null;
  if (s.kind === "cxnSp" || isStraightLine({ preset })) return "Line";
  // An empty box of the slide's layout is what it is waiting for.
  const waiting = promptKind(s);
  if (waiting) return PROMPT_NAMES[waiting];
  return s.info && s.info.has_text ? "Text box" : "Shape";
}

/// The status line for a shape that was just selected: what it is, and
/// the one thing to do next that is not obvious from looking at it.
function selectedSaying(s) {
  const name = plainName(s);
  if (s.kind === "pic" && s.depth === 0) return `${name} selected — double-click it to crop`;
  if (s.table && s.depth === 0) return `${name} selected — click a cell to type in it`;
  const waiting = promptKind(s);
  if (waiting) return `${name} selected — click ${waiting === "picture" ? "its button to choose a picture" : "it to type"}`;
  if (s.kind === "sp" && name !== "Line") return `${name} selected — click it again to type`;
  if (s.kind === "grpSp") return `${name} selected — double-click a piece of it to type there`;
  return `${name} selected`;
}

function shapeLabel(s) {
  if (s.info && s.info.name) return s.info.name;
  return `${kindLabel(s.kind)} ${s.id.slice(0, 6)}`;
}

/// The list of the slide's shapes in the Shape dropdown.
function paintShapeList() {
  const list = $("shapeList");
  if (slideShapes.length === 0) {
    list.replaceChildren(textNode("div", "hint", shapesAsked
      ? "This slide has no shapes."
      : "Loading\u2026"));
    $("shapeNote").textContent = "";
    return;
  }
  const rows = slideShapes.map((s) => {
    const b = document.createElement("button");
    b.className = "shapeRow" + (s.readable ? "" : " locked");
    b.setAttribute("aria-pressed", String(s.id === selectedId));
    b.style.marginLeft = (s.depth * 12) + "px";
    const hidden = !!(s.info && s.info.hidden);
    if (hidden) b.classList.add("isHidden");
    const kind = kindLabel(s.kind) + (s.readable ? "" : " \u00b7 view only") + (hidden ? " \u00b7 hidden" : "");
    b.append(textNode("div", "k", kind), textNode("div", "nm", shapeLabel(s)));
    b.dataset.id = s.id;
    b.addEventListener("click", (e) => {
      // Ctrl/Cmd-click collects the shape for grouping; a plain click
      // selects it as before. Two gestures for two different sets, so a
      // user cannot add to one while believing they are changing the other.
      if (e.ctrlKey || e.metaKey) toggleGroupMember(s.id);
      else selectShape(s.id);
    });
    return b;
  });
  list.replaceChildren(...rows);
  // A shape that is no longer on this slide cannot stay collected.
  for (const id of [...groupSet]) {
    if (!slideShapes.some((s) => s.id === id)) groupSet.delete(id);
  }
  paintGroupSet();

  const locked = slideShapes.filter((s) => !s.readable).length;
  $("shapeNote").className = locked ? "hint warn" : "hint";
  const n = slideShapes.length;
  $("shapeNote").textContent = locked === 0
    ? `${n} item${n === 1 ? "" : "s"} on this slide.`
    : `${n} item${n === 1 ? "" : "s"} on this slide; ${locked} can be viewed but not edited `
      + `here (usually pictures, tables and charts). Select one for details.`;
}

/// Selection outlines, positioned from the engine's own reported xfrm.
///
/// Percentages of the deck's own p:sldSz, so the boxes stay registered with
/// the engine PNG whatever size it is displayed at. A shape whose xfrm the
/// engine did not report gets no box -- an invented one would be a guess
/// drawn on top of a real render, which is exactly the kind of fabrication
/// this viewer is built not to do.
/// Where `s` is ON THE SLIDE, as `{x, y, cx, cy}` in slide EMUs: the
/// engine's `bounds` (every group round it applied), or for an engine that
/// does not report one, its own transform.
function slideBox(s) {
  const b = s && s.info && s.info.bounds;
  if (b) return { x: b.x, y: b.y, cx: b.cx, cy: b.cy };
  const x = s && s.info && s.info.xfrm;
  return x && x.off && x.ext ? { x: x.off.x, y: x.off.y, cx: x.ext.cx, cy: x.ext.cy } : null;
}

/// Everything inside group `g`, at any depth: in the flattened shape list
/// it is the run of entries right after `g` that sit deeper than it.
function membersOf(g) {
  const out = [];
  for (let j = slideShapes.indexOf(g) + 1; j < slideShapes.length && slideShapes[j].depth > g.depth; j++) {
    out.push(slideShapes[j]);
  }
  return out;
}

/// A GROUP is one object on the slide: one box, selected, moved, resized
/// and ordered as a whole (a table or chart made from the Insert menu is
/// one). What is inside it is reached by double-clicking -- or clicking the
/// selected group again -- on the piece to type in: the topmost piece with
/// text under the pointer.
function memberAt(id, clientX, clientY) {
  const g = slideShapes.find((x) => x.id === id);
  if (!g || g.kind !== "grpSp") return null;
  const r = $("overlay").getBoundingClientRect();
  if (r.width <= 0 || r.height <= 0) return null;
  const px = (clientX - r.left) / r.width * slideCx;
  const py = (clientY - r.top) / r.height * slideCy;
  const hits = membersOf(g).filter((m) => {
    const b = m.kind === "sp" ? (m.info && m.info.placed) || slideBox(m) : null;
    if (!b) return false;
    // The point in the piece's own axes: it may be turned with its group.
    const at = turned(px - (b.x + b.cx / 2), py - (b.y + b.cy / 2), -(b.rot_60kdeg || 0) / 60000);
    return Math.abs(at.x) <= b.cx / 2 && Math.abs(at.y) <= b.cy / 2;
  });
  return hits.length ? hits[hits.length - 1].id : null;
}

/// Type in what is at the pointer: the shape itself; for a group, the
/// piece of it there; for a table, the cell there.
function typeAt(id, clientX, clientY) {
  proofMenuSeq++;
  closeMenu();
  const table = tableOf(id);
  const cell = table ? cellAtPoint(table, clientX, clientY) : null;
  if (cell) { startCellTyping(id, cell[0], cell[1], { x: clientX, y: clientY }); return; }
  startTyping(memberAt(id, clientX, clientY) || id, { say: true });
}

function paintOverlay() {
  const ov = $("overlay");
  if (!ov) return;
  // A shape's box is the SAME element from one repaint to the next. A press
  // on it selects the shape, which repaints; were the box replaced then,
  // the release would land on a different element and the browser would
  // send the click to their common parent instead of to the shape.
  const had = new Map();
  for (const el of ov.children) had.set(el.dataset.id, el);
  const boxes = [];
  for (const s of slideShapes) {
    // One box per object ON the slide: what is inside a group is reached
    // through the group (`memberAt`), not boxed separately.
    if (s.depth !== 0) continue;
    const x = s.info && s.info.xfrm;
    if (!x || !x.off || !x.ext || slideCx <= 0 || slideCy <= 0) continue;
    let d = had.get(s.id);
    if (!d) {
      d = document.createElement("div");
      d.dataset.id = s.id;
      const id = s.id;
      d.addEventListener("pointerdown", (e) => hitDown(e, id));
      d.addEventListener("click", (e) => e.stopPropagation());
      // A double-click types in a shape, crops a picture, and asks for
      // the picture of an empty picture box.
      d.addEventListener("dblclick", (e) => {
        e.stopPropagation();
        const now = slideShapes.find((x) => x.id === id);
        if (now && now.kind === "pic") startCrop(id);
        else if (promptKind(now) === "picture") choosePictureFor(id);
        else typeAt(id, e.clientX, e.clientY);
      });
      // Marked words answer a click, so the pointer says so over them.
      d.addEventListener("pointermove", (e) => {
        d.style.cursor = proofAt(id, e.clientX, e.clientY) ? "pointer" : "";
      });
      // A shape the pointer rests on may be about to be dragged.
      d.addEventListener("pointerenter", () => hoverLift(id));
    }
    // A level line has no height to press on, and an upright one no width.
    const thinH = x.ext.cy < slideCy / 100, thinV = x.ext.cx < slideCx / 100;
    const cutOut = !!clip && clip.cut && clip.kind === "shapes" && clip.ids.includes(s.id);
    d.className = "hit" + (picked.has(s.id) ? " sel" : "")
      + (picked.size > 1 && picked.has(s.id) ? " multi" : "")
      + (cutOut ? " cut" : "") + (thinH ? " thinH" : "") + (thinV ? " thinV" : "")
      + (picked.has(s.id) && isStraightLine({ preset: s.info.geometry && s.info.geometry.preset }) ? " line" : "")
      + (s.info && s.info.hidden ? " ghost" : "");
    // A mirrored box is the same box, so only its turning is drawn.
    placeBox(d, { off: x.off, ext: x.ext, deg: (x.rot_60kdeg || 0) / 60000 }, thinH, thinV);
    d.title = shapeLabel(s);
    boxes.push(d);
  }
  // The handles last, so they are over every box -- and the crop view
  // over those.
  boxes.push(frameLayer(), cropLayer());
  // And a selected table's own lines and buttons.
  boxes.push(tableLayer());
  setChildren(ov, boxes);
  paintFrame();
  paintCrop();
  // The prompts of the boxes nothing has been put in yet.
  paintPrompts();
  paintTable();
  // A box being dragged stays where the pointer has it: a repaint that
  // happens to land mid-drag must not snap it back to where it started.
  paintDrag();
}

function clearSelection() {
  if (cropping) finishCrop(true);
  disarmDelete();
  // Clicking away from a shape is how typing in it ends.
  if (typing || cellTyping) stopTyping();
  picked.clear();
  selectedId = null;
  selectedShape = null;
  selectedText = null;
  $("sel").hidden = true;
  paintShapeList();
  paintOverlay();
  syncBar();
}

/// Select a shape, then bring the format bar and the typing field into
/// step with whatever the engine reported about it.
async function selectShape(id, quiet) {
  if (cropping && cropping.id !== id) finishCrop(true);
  // A quiet re-select of something already picked (after an edit, or as
  // one of several) leaves the rest of the selection alone; anything else
  // is "this one, and only this one".
  if (!(quiet && picked.has(id))) {
    picked.clear();
    picked.add(id);
  }
  try {
    await pickShape(id, quiet);
  } finally {
    syncBar();
    layoutTypeBox();
    scheduleLift();
  }
}

async function pickShape(id, quiet) {
  // Another shape's text must not be offered for this one while its own is
  // still being read.
  if (selectedId !== id) selectedText = null;
  selectedId = id;
  const s = slideShapes.find((x) => x.id === id);
  selectedShape = s && s.info ? s.info : null;
  paintShapeList();
  paintOverlay();
  $("sel").hidden = false;

  const head = $("selHead");
  head.className = "hint";
  if (!s) { head.textContent = "This shape is no longer on the slide"; return; }
  if (!quiet) setStatus(selectedSaying(s));

  if (!s.readable) {
    // The engine's own refusal, verbatim -- not a viewer paraphrase of it.
    head.className = "hint warn";
    head.textContent = s.why || "the engine declined to answer a shape query for this node";
    setXfrmFields(null);
    setRunEditors(null, "");
    $("textWrap").hidden = true;
    // grpSp is refused by the shape query but IS reachable by
    // set_shape_transform, so its fields stay live and absolute.
    const groupish = s.kind === "grpSp";
    for (const f of ["fx", "fy", "fw", "fh", "frot"]) $(f).disabled = !groupish;
    $("applyXfrm").disabled = !groupish;
    if (groupish) {
      head.textContent += "  —  but set_shape_transform does reach a group's own p:grpSpPr, "
        + "so the fields below still apply. They start empty because the engine did not report "
        + "current values; anything you leave blank is left unchanged.";
    }
    return;
  }

  for (const f of ["fx", "fy", "fw", "fh", "frot"]) $(f).disabled = false;
  $("applyXfrm").disabled = false;
  const x = selectedShape.xfrm;
  // Layer is 1-based for people; the engine's z_index is 0-based.
  head.textContent = `${selectedShape.name || kindLabel(s.kind)} \u00b7 ${kindLabel(s.kind)}`
    + ` \u00b7 layer ${(selectedShape.z_index ?? 0) + 1}`
    + (selectedShape.placeholder ? ` \u00b7 ${selectedShape.placeholder.type} placeholder` : "")
    + (x ? (x.provenance === "slide" ? "" : ` \u00b7 position from the ${x.provenance}`)
         : " \u00b7 position inherited");
  setXfrmFields(x);

  $("spName").value = selectedShape.name || "";
  // The alt-text boxes are NOT prefilled, because the engine's model
  // view does not report `p:cNvPr@descr`/`@title` yet -- a blank box
  // here means "unknown", not "the document says empty", and filling
  // it with "" would be the page asserting something it has not been
  // told. The `touched` flag below is what keeps an untouched box from
  // being sent at all.
  $("spDescr").value = "";
  $("spTitle").value = "";
  delete $("spDescr").dataset.touched;
  delete $("spTitle").dataset.touched;
  paintAdjust();
  // `has_text` is false for a shape whose text body is there but empty --
  // which is exactly the shape someone is about to type in -- so a plain
  // shape is asked for its text either way, and a "no" is taken quietly.
  if (!selectedShape.has_text && s.kind !== "sp") {
    $("textWrap").hidden = true;
    selectedText = null;
    // Still seed: fill and z-order apply to a shape with no text at all.
    seedStyleFields();
    return;
  }
  try {
    const res = await fetch("/api/model?q=" + encodeURIComponent(JSON.stringify({ kind: "text", object_id: id })));
    const body = await res.text();
    if (selectedId !== id) return;
    if (!res.ok) {
      selectedText = null;
      $("textWrap").hidden = !selectedShape.has_text;
      if (selectedShape.has_text) setRunEditors(null, body);
      seedStyleFields();
      return;
    }
    selectedText = JSON.parse(body);
    $("textWrap").hidden = false;
    setRunEditors(selectedText, "");
    seedStyleFields();
  } catch (e) {
    if (selectedId === id) { $("textWrap").hidden = false; setRunEditors(null, String(e)); }
  }
}

