// --- New slide ------------------------------------------------------------------
//
// "New slide" asks what kind: a title slide, a title with text under it,
// two columns, a picture with its caption, or nothing at all. The engine
// finds the presentation's own layout of that kind, or builds one for it
// (`add_slide{layout, near}`, op set 0.27), and the slide arrives holding
// that layout's boxes, empty: each in the layout's place, its text in the
// theme's fonts and colours once there is some. Every slide of a kind
// therefore lines up with every other, and follows the theme when it
// changes.
//
// The page draws none of it. An empty box is nothing in the engine's
// picture; what shows in the editor is a prompt over it (`prompts.js`).

/// Show the kinds of slide by the button that was pressed; pressed again,
/// that button puts them away.
function openSlideKinds(anchor) {
  const pop = $("slidePop");
  const wasOpen = !pop.hidden && pop.dataset.from === anchor.id;
  closePops();
  if (wasOpen) return;
  pop.dataset.from = anchor.id;
  // A button inside a dropdown went away with the dropdown: the kinds
  // open under the bar button that dropdown hangs from.
  placePop(pop, anchor.getClientRects().length ? anchor : $("optSlide"));
}

/// The kinds of slide, while they show: the arrows go from one kind to
/// the next, and Esc puts them away. Enter and Space take the kind that
/// has the focus, which is a button's own doing.
function keySlideKinds(e) {
  if ($("slidePop").hidden) return false;
  const step = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 }[e.key];
  if (e.key === "Escape") closePops();
  else if (step) {
    const kinds = [...$("slidePop").querySelectorAll("button[data-layout]")];
    const at = kinds.indexOf(document.activeElement);
    const to = at < 0 ? (step > 0 ? 0 : kinds.length - 1) : (at + step + kinds.length) % kinds.length;
    kinds[to].focus();
  } else return false;
  e.preventDefault();
  return true;
}

/// What to say once a slide of `layout` has arrived.
const NEW_SLIDE_SAYING = {
  title: "Title slide added — click a box to type in it",
  title_text: "Slide added — click a box to type in it",
  two_columns: "Slide added — click a box to type in it",
  picture_caption: "Slide added — click a box to fill it",
  blank: "Blank slide added",
};

/// Add a slide of `layout` (one of the engine's five kinds) after the
/// last one, and go to it. It is given the design of the slide being
/// shown, where the presentation has more than one.
async function addSlide(layout) {
  closePops();
  if (typing || cellTyping || typingStop) await stopTyping();
  // The engine reports the new slide's index; go there, since a user who
  // just made a slide almost certainly wants to see it.
  const made = (result) => {
    const entry = result && (result.applied || []).find((a) => a.op === "add_slide");
    return entry && Number.isInteger(entry.slide) ? entry.slide : current;
  };
  const kind = { layout };
  if (slideCount > 0) kind.near = current;
  const result = await postEdit({ ops: [{ add_slide: kind }] }, "add_slide", null, { land: made });
  if (result) setStatus(NEW_SLIDE_SAYING[layout] || "Slide added");
}
