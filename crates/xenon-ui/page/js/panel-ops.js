/// Delete the selected shapes. Straight away, as in every editor: Undo
/// brings them back. (It used to ask twice, when there was no undo.)
let deleteArmed = false;

function disarmDelete() {
  deleteArmed = false;
  const b = $("deleteShapeBtn");
  if (b) { setLabel(b, "Delete shape"); b.classList.remove("primary"); }
  $("fbDel").classList.remove("armed");
}

async function deleteSelected() {
  if (!selectedId) return;
  disarmDelete();
  // Whatever was being typed in it goes with it.
  dropTyping();
  const targets = picked.size ? [...picked] : [selectedId];
  // What is going, in a person's word for it, while it can still be asked.
  const one = slideShapes.find((s) => s.id === targets[0]);
  const what = targets.length > 1 ? `${targets.length} shapes` : one ? plainName(one) : "Shape";
  for (const target of targets) forgetShapeNotes(target);
  // Cleared before the round trip: the shapes are about to stop existing,
  // and leaving them selected would have `loadShapes` try to re-read them.
  clearSelection();
  if (await postEdit({ ops: targets.map((target) => ({ delete_shape: { target } })) }, "delete_shape")) {
    setStatus(`${what} deleted \u2014 Ctrl+Z brings ${targets.length > 1 ? "them" : "it"} back`);
  }
}

/// Seed the insert boxes with a shape that will actually be visible: a
/// third of the slide, roughly centred, in the deck's own EMU space rather
/// than a guessed constant.
function seedInsertDefaults() {
  const w = Math.round(slideCx / 3);
  const h = Math.round(slideCy / 5);
  $("nx").value = Math.round((slideCx - w) / 2);
  $("ny").value = Math.round((slideCy - h) / 2);
  $("nw").value = w;
  $("nh").value = h;
}

// ---------------------------------------------------------------------------
// Style, appearance, arrange. Every one of these is a single frozen-grammar
// transaction; none composes an op the engine does not have.
// ---------------------------------------------------------------------------

/// The engine's own reported props for the CHOSEN paragraph/run, or null
/// when that coordinate does not exist. Read rather than remembered:
/// B/I/U are toggles, and toggling against a stale local guess is how a UI
/// ends up fighting the document.
function firstRunProps() {
  if (!selectedText) return null;
  const p = (selectedText.paragraphs || [])[pIdx()];
  const r = p && (p.runs || [])[rIdx()];
  return r ? r.props || {} : null;
}

function normHex(id) {
  const raw = $(id).value.trim().replace(/^#/, "");
  return /^[0-9a-fA-F]{6}$/.test(raw) ? raw : null;
}

/// The paragraph and run the text ops act on. Read from the boxes every
/// time rather than remembered, so what the user last typed is what the
/// next op uses.
function pIdx() { return Math.max(0, Math.round(numOrNull("pIdx") ?? 0)); }
function rIdx() { return Math.max(0, Math.round(numOrNull("rIdx") ?? 0)); }
function runTarget() { return `${selectedId}:p${pIdx()}:r${rIdx()}`; }
function paraTarget() { return `${selectedId}:p${pIdx()}`; }

async function applyLine() {
  if (!selectedId) return;
  const op = { target: selectedId };
  const hex = normHex("lnHex");
  if (hex) op.color_rgb = hex;
  else if ($("lnHex").value.trim() !== "") {
    logEdit("Outline colour must be a six-digit hex value, such as 1F6FEB", "bad");
    return;
  }
  const w = numOrNull("lnW");
  if (w !== null) op.width_emu = Math.round(w);
  if (Object.keys(op).length === 1) {
    logEdit("Outline: enter a colour, a width, or both", "bad");
    return;
  }
  await postEdit({ ops: [{ set_shape_line: op }] }, "set_shape_line");
}

async function insertParagraph() {
  if (!selectedId) return;
  await postEdit(
    { ops: [{ insert_paragraph: { target: selectedId, at: pIdx(), text: $("newText").value } }] },
    "insert_paragraph"
  );
}

async function deleteParagraph() {
  if (!selectedId) return;
  await postEdit({ ops: [{ delete_paragraph: { target: paraTarget() } }] }, "delete_paragraph");
}

async function insertRun() {
  if (!selectedId) return;
  await postEdit(
    { ops: [{ insert_run: { target: paraTarget(), at: rIdx(), text: $("newText").value } }] },
    "insert_run"
  );
}

async function deleteRun() {
  if (!selectedId) return;
  await postEdit({ ops: [{ delete_run: { target: runTarget() } }] }, "delete_run");
}

async function setLink(clear) {
  if (!selectedId) return;
  // null removes; an empty string is a rejected VALUE, not a removal, so
  // the page must not send one by accident.
  const raw = $("linkUrl").value.trim();
  if (!clear && raw === "") {
    logEdit("Link: enter a web address, or use Remove link", "bad");
    return;
  }
  await postEdit(
    { ops: [{ set_run_hyperlink: { target: runTarget(), url: clear ? null : raw } }] },
    "set_run_hyperlink"
  );
}

async function applyRunStyle(overrides) {
  if (!selectedId) return;
  const props = firstRunProps();
  if (!props) {
    logEdit("set_run_style: the engine reported no run 0 for this shape", "bad");
    return;
  }
  const op = { target: runTarget() };
  Object.assign(op, overrides || {});
  if (!overrides) {
    const sz = numOrNull("szPt");
    if (sz !== null) op.size_centipt = Math.round(sz * 100);
    const hex = normHex("txHex");
    if (hex) op.color_rgb = hex;
    else if ($("txHex").value.trim() !== "") {
      logEdit("Colour must be a six-digit hex value, such as 1F6FEB", "bad");
      return;
    }
  }
  if (Object.keys(op).length === 1) {
    logEdit("Text style: enter a size, a colour, or both", "bad");
    return;
  }
  await postEdit({ ops: [{ set_run_style: op }] }, "set_run_style");
}

async function toggleRunStyle(field) {
  const props = firstRunProps();
  if (!props) {
    logEdit("set_run_style: the engine reported no run 0 for this shape", "bad");
    return;
  }
  // `u` is reported as a keyword ("none", "sng", ...) but written as a
  // boolean -- the engine's own asymmetry, surfaced rather than hidden.
  const current = field === "underline" ? props.u !== "none" : !!props[field === "bold" ? "b" : "i"];
  await applyRunStyle({ [field]: !current });
}

/// The largest image this page will try to send.
///
/// The engine embeds up to 32 MiB and the server accepts a 48 MiB body;
/// base64 costs a third on top of the file, so this is the figure that
/// keeps a send inside both. Checked here so an oversized file gets a
/// sentence rather than a failed request.
const MAX_PICTURE_BYTES = 32 * 1024 * 1024;

/// Fill the selected shape with an image the user picks.
///
/// The page reads the file and encodes it, rather than handing the
/// server a path to read: a file input reaches anywhere the user can
/// browse, and the op then goes through `/api/edit` like every other
/// edit instead of needing a route of its own.
async function pickPicture(file) {
  if (!selectedId || !file) return;
  if (file.size > MAX_PICTURE_BYTES) {
    logEdit(`That image is ${(file.size / 1048576).toFixed(1)} MB; the limit is 32 MB`, "bad");
    return;
  }
  const format = {
    "image/png": "png",
    "image/jpeg": "jpeg",
    "image/gif": "gif",
    "image/bmp": "bmp",
    "image/tiff": "tiff",
  }[file.type];
  if (!format) {
    logEdit(`${file.type || "That file"} is not a supported image format (PNG, JPEG, GIF, BMP or TIFF)`, "bad");
    return;
  }

  setStatus("Reading image…");
  let base64;
  try {
    base64 = await new Promise((resolve, reject) => {
      const reader = new FileReader();
      // readAsDataURL gives "data:<type>;base64,<payload>"; the op wants
      // the payload alone.
      reader.onload = () => resolve(String(reader.result).split(",")[1] || "");
      reader.onerror = () => reject(reader.error || new Error("could not read the file"));
      reader.readAsDataURL(file);
    });
  } catch (e) {
    logEdit("Could not read that image: " + e, "bad");
    setStatus("");
    return;
  }

  await postEdit(
    {
      ops: [
        {
          set_shape_picture_fill: {
            target: selectedId,
            format,
            image_base64: base64,
          },
        },
      ],
    },
    "set_shape_picture_fill"
  );
}

/// Write a two-stop gradient from the Fill colour to the Gradient-to one.
///
/// Two stops rather than an editable list: the op takes up to sixteen,
/// but a from/to pair is what a panel this size can ask for clearly, and
/// a caller wanting more can compose the op directly.
async function applyGradient() {
  if (!selectedId) return;
  const from = normHex("fillHex");
  const to = normHex("gradTo");
  if (!from || !to) {
    logEdit("A gradient needs two colours: Colour and Gradient to", "bad");
    return;
  }
  const angle = $("gradAngle").value;
  const op = {
    target: selectedId,
    stops: [
      { pos_pct1000: 0, color_rgb: from },
      { pos_pct1000: 100000, color_rgb: to },
    ],
  };
  // An absent angle means radial -- see the op's own grammar. The empty
  // option is how the panel says that, so it must NOT send the field.
  if (angle !== "") op.angle_60kdeg = Number(angle);
  await postEdit({ ops: [{ set_shape_gradient: op }] }, "set_shape_gradient");
}

async function applyFill(kind) {
  if (!selectedId) return;
  let fill;
  if (kind === "none") {
    fill = "none";
  } else {
    const hex = normHex("fillHex");
    if (!hex) { logEdit("Fill colour must be a six-digit hex value, such as 1F6FEB", "bad"); return; }
    fill = { solid: hex };
  }
  await postEdit({ ops: [{ set_shape_fill: { target: selectedId, fill } }] }, "set_shape_fill");
}

async function applyAlign() {
  if (!selectedId) return;
  const value = $("align").value;
  // The empty option is JSON null, which CLEARS the attribute -- a real
  // request, distinct from not sending the field at all.
  const align = value === "" ? null : value;
  await postEdit(
    { ops: [{ set_paragraph_align: { target: paraTarget(), align } }] },
    "set_paragraph_align"
  );
}

// ---------------------------------------------------------------------------
// Slide lifecycle.
//
// All three act on `current` -- the slide on screen -- rather than on a
// selected shape, and all three change which slides exist or what order
// they are in, so each reloads the deck state rather than just the slide.
// ---------------------------------------------------------------------------

