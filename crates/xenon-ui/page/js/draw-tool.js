// ---------------------------------------------------------------------------
// Drawing a shape on the slide.
//
// Pick a tool, press on the slide, drag to the opposite corner, let go: the
// shape is added where the box was drawn. The page only measures the box --
// as fractions of the slide picture, turned into the deck's own EMU -- and
// sends one `add_shape`; the shape appears when the engine has added it and
// drawn the slide again. Nothing here draws the shape itself.
// ---------------------------------------------------------------------------
/// The armed tool's `add_shape` kind, or null when none is.
let drawKind = null;
/// Where the current drag started, in client pixels; null between drags.
let drawFrom = null;

const DRAW_WORDS = { textbox: "text box", rectangle: "rectangle", ellipse: "ellipse", line: "line" };
/// Which outline a drawn rectangle becomes, whether a drawn line gets
/// arrowheads, and what to call it while it is being drawn.
let drawOpts = { preset: null, arrow: null, name: null };
/// The fill a drawn rectangle or ellipse starts with. `add_shape` gives a
/// shape no fill and no outline, which for a shape with no text is nothing
/// to see at all; a person who has just drawn a rectangle expects to see a
/// rectangle. The colour is Office's own default accent, changed in one
/// click under Shape, Fill.
const DRAWN_FILL = "4472C4";

function armDraw(kind, opts) {
  if (slideCount === 0) return;
  const next = { preset: (opts && opts.preset) || null, arrow: (opts && opts.arrow) || null, name: (opts && opts.name) || null };
  if (drawKind === kind && drawOpts.preset === next.preset && drawOpts.arrow === next.arrow) { disarmDraw(); return; }
  drawKind = kind;
  drawOpts = next;
  drawFrom = null;
  $("drawLayer").hidden = false;
  $("rubber").style.display = "none";
  $("rubber").className = kind === "line" ? "line" : "";
  for (const b of document.querySelectorAll(".tool[data-draw]")) {
    b.setAttribute("aria-pressed", String(b.dataset.draw === kind
      && (b.dataset.preset || null) === next.preset && (b.dataset.arrow || null) === next.arrow));
  }
  if (typing || cellTyping) stopTyping();
  closePops();
  setStatus(`Drag on the slide to draw the ${next.name || DRAW_WORDS[kind]}. Press Esc to cancel.`);
}

function disarmDraw() {
  drawKind = null;
  drawFrom = null;
  $("drawLayer").hidden = true;
  $("rubber").style.display = "none";
  for (const b of document.querySelectorAll(".tool[data-draw]")) b.setAttribute("aria-pressed", "false");
}

