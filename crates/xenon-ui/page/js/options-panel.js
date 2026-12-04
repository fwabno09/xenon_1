function editOpen() {
  return !$("edit").hidden;
}

/// Show one of the edit panel's three tabs ("slide", "shape" or "text").
function showTab(name) {
  for (const tab of document.querySelectorAll(".tab")) {
    tab.setAttribute("aria-selected", String(tab.dataset.tab === name));
  }
  $("editBody").className = "on-" + name;
}

/// Which of the three option dropdowns is open ("slide", "shape" or
/// "text"), or null.
let optionsOpen = null;

function markOptions() {
  for (const b of document.querySelectorAll(".optBtn")) {
    b.setAttribute("aria-expanded", String(b.dataset.opt === optionsOpen));
  }
}

function closeOptions() {
  $("edit").hidden = true;
  optionsOpen = null;
  markOptions();
}

/// Open one of the three sets of options as a dropdown under its own
/// button -- everything that used to be a tab of the panel on the right.
/// A dropdown, not a panel: it floats over the slide and takes no room
/// from it, and it closes on a press anywhere else.
function openOptions(name) {
  if (optionsOpen === name) { closeOptions(); return; }
  closePops();
  const button = $("opt" + name[0].toUpperCase() + name.slice(1));
  tidySections(name);
  // Opened while text is being typed, a dropdown describes that text: it
  // is brought up to date behind the scenes (typing goes to the engine
  // without the page's own account of the shape being read again).
  if (typing) panelCatchesUp();
  showTab(name);
  const panel = $("edit");
  panel.hidden = false;
  optionsOpen = name;
  markOptions();
  $("report").hidden = true;
  seedInsertDefaults();
  const at = button.getBoundingClientRect();
  const top = at.bottom + 6;
  panel.style.top = top + "px";
  panel.style.maxHeight = Math.max(160, window.innerHeight - top - 12) + "px";
  panel.style.left = Math.max(8, Math.min(at.left, window.innerWidth - panel.offsetWidth - 8)) + "px";
}

/// The keyboard's way in ("e"): the options for what is being worked on.
function toggleEdit() {
  if (editOpen()) closeOptions();
  else openOptions(typing ? "text" : selectedId ? "shape" : "slide");
}

/// What each op is called in the log -- the same words the panel uses.
const OP_LABELS = {
  set_run_text: "Text edited", set_run_style: "Text style", set_run_font: "Font",
  set_run_highlight: "Highlight", set_run_strike: "Strikethrough", set_run_caps: "Caps",
  set_run_spacing: "Letter spacing", set_run_baseline: "Baseline", set_run_underline: "Underline",
  set_run_language: "Language", set_run_hyperlink: "Link", split_run: "Text split for formatting",
  set_picture_crop: "Crop",
  set_paragraph_align: "Alignment", set_paragraph_bullet: "Bullet", set_paragraph_level: "Level",
  set_paragraph_indent: "Indent", set_paragraph_direction: "Direction",
  set_paragraph_line_spacing: "Line spacing", set_paragraph_space_before: "Space before",
  set_paragraph_space_after: "Space after", set_paragraph_bullet_size: "Bullet size",
  set_paragraph_bullet_color: "Bullet colour", set_paragraph_bullet_font: "Bullet font",
  insert_paragraph: "Paragraph added", delete_paragraph: "Paragraph removed",
  insert_run: "Run added", delete_run: "Run removed",
  set_shape_transform: "Position and size", set_shape_fill: "Fill", set_shape_gradient: "Gradient",
  set_shape_picture_fill: "Picture fill", set_shape_line: "Outline", set_shape_shadow: "Shadow",
  set_shape_soft_edge: "Soft edge", set_shape_line_dash: "Dash", set_shape_line_cap: "Line ends",
  set_shape_line_join: "Corners", set_shape_line_arrows: "Arrowheads",
  set_shape_geometry: "Shape changed", set_shape_adjust: "Handles moved",
  set_shape_name: "Shape name", set_shape_alt_text: "Alt text",
  set_shape_text_anchor: "Text anchor", set_shape_text_wrap: "Wrapping",
  set_shape_text_inset: "Text insets", set_shape_text_vertical: "Text direction",
  set_shape_autofit: "Overflow", set_shape_text_columns: "Columns",
  set_shape_text_anchor_center: "Block centring",
  add_shape: "Shape added", delete_shape: "Shape deleted", duplicate_shape: "Shape duplicated",
  reorder_shape_z: "Order", group_shapes: "Grouped", ungroup_shapes: "Ungrouped",
  add_slide: "Slide added", delete_slide: "Slide deleted", duplicate_slide: "Slide duplicated",
  reorder_slide: "Slide moved", add_title: "Title added", set_slide_background: "Background",
  set_slide_size: "Slide size", set_slide_hidden: "Slide visibility", set_slide_name: "Slide name",
  set_shape_hidden: "Shape visibility", set_shape_fill_alpha: "Fill transparency",
  set_shape_line_alpha: "Outline transparency", set_slide_transition: "Transition",
  set_slide_advance: "Slide timing", set_slide_notes: "Speaker notes",
  align_shapes: "Aligned", distribute_shapes: "Distributed",
  reset_all: "All edits reset", undo: "Undo", redo: "Redo", nudge: "Moved", add_picture: "Picture added",
  add_table: "Table added", set_table_cell_text: "Cell text", insert_table_row: "Row added",
  delete_table_row: "Row deleted", insert_table_column: "Column added", delete_table_column: "Column deleted",
  set_table_column_width: "Column width", set_table_row_height: "Row height",
};

function opLabel(name) {
  if (OP_LABELS[name]) return OP_LABELS[name];
  const s = String(name).replace(/^set_/, "").replace(/_/g, " ");
  return s.charAt(0).toUpperCase() + s.slice(1);
}

/// One log entry: a short line a person reads, and -- one click away --
/// the engine's exact reply, which is what a bug report wants.
function logEdit(text, cls, raw) {
  const box = $("editLog");
  if (box.dataset.empty !== "no") { box.replaceChildren(); box.dataset.empty = "no"; }
  const entry = document.createElement("div");
  entry.className = "logEntry " + (cls || "");
  entry.append(textNode("div", "logLine", text));
  if (raw) {
    const detail = textNode("pre", "logRaw", raw);
    detail.hidden = true;
    entry.append(detail);
    entry.classList.add("hasRaw");
    entry.title = "Show the engine's reply";
    entry.addEventListener("click", () => { detail.hidden = !detail.hidden; });
  }
  box.prepend(entry);
}

/// The human part of a refusal: the record's own `message`, with the
/// leading `E_CODE:` and the op name it repeats taken off.
function refusalReason(body) {
  try {
    const rec = JSON.parse(body);
    // The engine names the object it refused on by its 32-digit id,
    // which identifies it exactly and means nothing to a reader; the
    // id stays in the full reply, one click away.
    const why = String(rec.message || body)
      .replace(/^E_[A-Z_]+:\s*/, "")
      .replace(/^[a-z_]+:\s*/, "")
      .replace(/^[a-z_]+ target [0-9a-f]{32}(?::p\d+(?::r\d+)?)?:\s*/i, "")
      .replace(/^(?:shape|target|group)\s+[0-9a-f]{32}(?::p\d+(?::r\d+)?)?:\s*/i, "")
      // "shape <id> has no ..." reads as "This shape has no ...".
      .replace(/\b(?:shape|group)\s+[0-9a-f]{32}\b/gi, "this shape")
      .replace(/\b[0-9a-f]{32}\b/g, "the selected item");
    return why.charAt(0).toUpperCase() + why.slice(1);
  } catch (e) { return body; }
}

