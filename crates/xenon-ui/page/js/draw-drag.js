/// Whether a drag carries files (and not, say, text or a slide's picture).
function dragHasFiles(e) {
  return !!e.dataTransfer && [...(e.dataTransfer.types || [])].includes("Files");
}

/// The pointer's place on the slide as fractions 0..1, clamped to it: a
/// drag that runs off the edge draws up to the edge.
function slideFraction(e) {
  const r = $("canvasWrap").getBoundingClientRect();
  const clamp = (v) => Math.max(0, Math.min(1, v));
  return {
    x: r.width > 0 ? clamp((e.clientX - r.left) / r.width) : 0,
    y: r.height > 0 ? clamp((e.clientY - r.top) / r.height) : 0,
  };
}

function paintRubber(a, b) {
  // The line tool shows the line: which diagonal of the dragged box it is.
  $("rubber").classList.toggle("rising", drawKind === "line" && (b.x - a.x) * (b.y - a.y) < 0);
  const box = $("rubber").style;
  box.display = "block";
  box.left = (100 * Math.min(a.x, b.x)) + "%";
  box.top = (100 * Math.min(a.y, b.y)) + "%";
  box.width = (100 * Math.abs(a.x - b.x)) + "%";
  box.height = (100 * Math.abs(a.y - b.y)) + "%";
}

function drawStart(e) {
  if (!drawKind || e.button !== 0) return;
  e.preventDefault();
  drawFrom = { at: slideFraction(e), cx: e.clientX, cy: e.clientY };
  try { $("drawLayer").setPointerCapture(e.pointerId); } catch (err) { /* still works uncaptured */ }
  paintRubber(drawFrom.at, drawFrom.at);
}

function drawMove(e) {
  if (!drawFrom) return;
  paintRubber(drawFrom.at, slideFraction(e));
}

function drawEnd(e) {
  return asOneStep(() => drawEndNow(e));
}

async function drawEndNow(e) {
  if (!drawFrom || !drawKind) return;
  const kind = drawKind;
  const opts = drawOpts;
  const a = drawFrom.at;
  const b = slideFraction(e);
  // A press and release in one place is a click, not a drag. It still
  // means "put one here", so it gets a sensibly sized box at that spot
  // rather than a shape a few pixels across.
  const dragged = Math.hypot(e.clientX - drawFrom.cx, e.clientY - drawFrom.cy) >= 6;
  disarmDraw();
  if (kind === "line") { await drawLine(a, b, dragged, opts.arrow); return; }

  let x = Math.min(a.x, b.x) * slideCx;
  let y = Math.min(a.y, b.y) * slideCy;
  let w = Math.abs(a.x - b.x) * slideCx;
  let h = Math.abs(a.y - b.y) * slideCy;
  if (!dragged || w < slideCx / 200 || h < slideCy / 200) {
    w = slideCx / 3;
    h = kind === "textbox" ? slideCy / 9 : slideCy / 4;
    x = Math.min(a.x * slideCx, slideCx - w);
    y = Math.min(a.y * slideCy, slideCy - h);
  }
  const op = {
    slide: current,
    kind,
    off_emu: { x: Math.round(x), y: Math.round(y) },
    ext_emu: { cx: Math.max(1, Math.round(w)), cy: Math.max(1, Math.round(h)) },
  };
  // Every drawn shape gets a text body, empty: a text box is made to be
  // typed in, and any other shape can be typed in later. (With no `text`
  // at all the engine writes a shape that can never hold any.)
  op.text = "";

  const result = await postEdit({ ops: [{ add_shape: op }] }, "add_shape");
  const created = result && (result.applied || []).map((done) => done.created).find(Boolean);
  if (!created) return;
  forgetShapeNotes(created);
  if (kind === "textbox") {
    anchorOf.set(created, "top");
  } else {
    // A drawn shape starts the way every editor starts one: the outline
    // that was chosen, filled, with whatever is typed in it later white
    // and in the middle.
    const ops = [];
    if (opts.preset) ops.push({ set_shape_geometry: { target: created, preset: opts.preset } });
    ops.push(
      { set_shape_fill: { target: created, fill: { solid: tone("accent1", DRAWN_FILL) } } },
      { set_shape_text_anchor: { target: created, anchor: "middle" } },
      { set_paragraph_align: { target: `${created}:p0`, align: "center" } },
      { set_run_style: { target: `${created}:p0:r0`, color_rgb: tone("lt1", "FFFFFF") } },
    );
    if (await postEdit({ ops }, "set_shape_fill")) anchorOf.set(created, "middle");
  }
  await selectShape(created);
  if (kind === "textbox") {
    // Straight into typing, on the slide, in the box just drawn. Left
    // empty, the box is taken away again when the typing ends.
    await startTyping(created, { fresh: true });
  } else {
    const word = opts.name || DRAW_WORDS[kind];
    setStatus(`${word[0].toUpperCase()}${word.slice(1)} added \u2014 drag it to move it, click it again to type in it`);
  }
}

function drawCancel() {
  if (!drawFrom) return;
  drawFrom = null;
  $("rubber").style.display = "none";
}

