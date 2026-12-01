// --- Colours ---------------------------------------------------------------
/// The common colours: a row of greys, a row of strong colours, then three
/// lighter and three darker steps of each strong colour, computed rather
/// than listed so the columns stay true to the row they come from.
const PAL_GREYS = ["000000", "434343", "666666", "999999", "B7B7B7", "CCCCCC", "D9D9D9", "EFEFEF", "F3F3F3", "FFFFFF"];
const PAL_VIVID = ["C00000", "FF0000", "FF9900", "FFD400", "33CC33", "00C2C7", "2E7DF6", "0033CC", "8A2BE2", "FF2D95"];

/// `hex` moved `t` of the way toward `toward` (both "RRGGBB").
function mixHex(hex, toward, t) {
  const from = parseInt(hex, 16), to = parseInt(toward, 16);
  let out = "";
  for (const shift of [16, 8, 0]) {
    const a = (from >> shift) & 255, b = (to >> shift) & 255;
    out += Math.round(a + (b - a) * t).toString(16).padStart(2, "0");
  }
  return out.toUpperCase();
}

function paletteRows() {
  const rows = [PAL_GREYS, PAL_VIVID];
  for (const t of [0.8, 0.6, 0.38]) rows.push(PAL_VIVID.map((c) => mixHex(c, "FFFFFF", t)));
  for (const t of [0.22, 0.44, 0.64]) rows.push(PAL_VIVID.map((c) => mixHex(c, "000000", t)));
  return rows;
}

/// What to do with the colour chosen in the open palette, and the control
/// it hangs from.
let palPick = null;
let palAnchor = null;
let menuAnchor = null;

function buildPalette() {
  const cells = [];
  paletteRows().forEach((row, i) => {
    if (i === 2 || i === 5) cells.push(textNode("div", "gap", ""));
    for (const hex of row) {
      const b = textNode("button", "sw", "");
      b.type = "button";
      b.dataset.hex = hex;
      b.style.setProperty("--c", "#" + hex);
      b.title = "#" + hex;
      b.setAttribute("aria-label", "Colour " + hex);
      b.addEventListener("click", () => choosePaletteColour(hex));
      cells.push(b);
    }
  });
  $("palGrid").replaceChildren(...cells);
}

/// Put a pop-up under the control it belongs to, kept inside the window.
function placePop(pop, anchor) {
  pop.hidden = false;
  pop.style.maxHeight = "";
  pop.style.overflowY = "";
  const a = anchor.getBoundingClientRect();
  const full = pop.offsetHeight;
  // Under what opened it, or over it where only that has the room; never
  // ON it. A pop-up taller than its room scrolls: moved to the top of the
  // window it covered the Xenon button, which then could not be pressed.
  const under = window.innerHeight - a.bottom - 14, over = a.top - 14;
  const below = full <= under || under >= over;
  const room = Math.max(80, below ? under : over);
  if (full > room) {
    pop.style.overflowY = "auto";
    pop.style.maxHeight = room + "px";
    // max-height may not count the padding: take off what it left over.
    const extra = pop.offsetHeight - room;
    if (extra > 0) pop.style.maxHeight = (room - extra) + "px";
  }
  const w = pop.offsetWidth, h = pop.offsetHeight;
  const top = below ? a.bottom + 6 : Math.max(8, a.top - h - 6);
  pop.style.left = Math.max(8, Math.min(a.left, window.innerWidth - w - 8)) + "px";
  pop.style.top = top + "px";
}

/// Open the palette under `anchor`. `opts.value` is the colour to mark as
/// current, `opts.none` the label of a "no colour" choice (omitted where
/// the document has no such thing), `opts.onPick` receives "RRGGBB" or,
/// for that choice, null.
function openPalette(anchor, opts) {
  closeMenu();
  if (!$("palette").hidden && palAnchor === anchor) { closePalette(); return; }
  palPick = opts.onPick;
  palAnchor = anchor;
  const cur = String(opts.value || "").toUpperCase();
  for (const b of $("palGrid").querySelectorAll(".sw")) b.classList.toggle("on", b.dataset.hex === cur);
  $("palNone").hidden = !opts.none;
  if (opts.none) setLabel($("palNone"), opts.none);
  $("palHex").value = cur;
  if (/^[0-9A-F]{6}$/.test(cur)) $("palNative").value = "#" + cur.toLowerCase();
  placePop($("palette"), anchor);
}

function closePalette() {
  $("palette").hidden = true;
  palPick = null;
  palAnchor = null;
}

function choosePaletteColour(hex) {
  const pick = palPick;
  closePalette();
  if (pick) pick(hex);
  refocusTyping();
}

/// The custom row: whatever is typed in the hex box, if it is a colour.
function useCustomColour() {
  const raw = $("palHex").value.trim().replace(/^#/, "").toUpperCase();
  if (!/^[0-9A-F]{6}$/.test(raw)) {
    setStatus("A custom colour is six hex digits, such as 1F6FEB");
    $("palHex").focus();
    return;
  }
  choosePaletteColour(raw);
}

/// A small list of choices under a bar button. `items` is `[{label, run}]`.
/// Bumped for each marked word clicked, and by every press after it: a
/// menu whose suggestions arrive late must not open over something else.
let proofMenuSeq = 0;

function openMenu(anchor, items) {
  closePalette();
  if (!$("menu").hidden && menuAnchor === anchor) { closeMenu(); return; }
  menuAnchor = anchor;
  $("menu").replaceChildren(...items.map((it) => {
    // A heading over the choices that follow it: words, not a choice.
    if (it.heading) return textNode("div", "mHead", it.heading);
    if (it.note) return textNode("div", "mNote " + it.kind, it.note);
    const b = textNode("button", it.cls || "", it.label);
    // A picture, when the choice has one: a copy of an icon already on the
    // page, so nothing is drawn from markup here.
    if (it.icon) b.prepend(it.icon.cloneNode(true));
    else if (it.ic) b.prepend(icon(it.ic));
    if (it.hint) b.append(textNode("span", "mHint", it.hint));
    b.type = "button";
    b.setAttribute("role", "menuitem");
    b.addEventListener("click", () => { closeMenu(); it.run(); refocusTyping(); });
    return b;
  }));
  placePop($("menu"), anchor);
}

function closeMenu() {
  $("menu").hidden = true;
  menuAnchor = null;
}

/// The panel's colour boxes, and what applying each one means. Each gets a
/// swatch that opens the palette; choosing there fills the box and applies
/// it, the way choosing in the bar does. `null` only fills the box (the
/// gradient's second colour is applied by its own button, with the first).
const COLOUR_FIELDS = {
  bgHex: () => applyBackground("solid"),
  fillHex: () => applyFill("solid"),
  gradTo: null,
  lnHex: () => applyLine(),
  txHex: () => applyRunStyle(null),
  tHl: () => applyHl(),
  pBulClr: () => applyBulClr(),
};

function paintColourFields() {
  for (const id of Object.keys(COLOUR_FIELDS)) {
    const sw = $(id).nextElementSibling;
    if (!sw) continue;
    const hex = normHex(id);
    sw.classList.toggle("empty", !hex);
    sw.style.setProperty("--c", hex ? "#" + hex : "transparent");
  }
}

function initColourFields() {
  for (const [id, apply] of Object.entries(COLOUR_FIELDS)) {
    const input = $(id);
    const wrap = textNode("span", "clrField", "");
    const sw = textNode("button", "swBtn", "");
    sw.type = "button";
    sw.title = "Choose a colour";
    sw.setAttribute("aria-label", "Choose a colour");
    input.replaceWith(wrap);
    wrap.append(input, sw);
    input.addEventListener("input", paintColourFields);
    sw.addEventListener("click", () => openPalette(sw, {
      value: normHex(id) || "",
      onPick: (hex) => {
        input.value = hex;
        paintColourFields();
        if (apply) apply();
      },
    }));
  }
  paintColourFields();
}

