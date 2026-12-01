// ---------------------------------------------------------------------------
// Folding sections.
//
// Sixteen sections of controls in a 378px column is a scroll, and the
// one a person wants is rarely the one on screen. Each `<h2>` folds
// the run of elements between it and the next heading.
//
// **Computed from the DOM rather than written into the markup**, which
// is why there is no `<details>` here: every control in this panel is
// addressed by id from somewhere else in this file, several are
// toggled with the `hidden` attribute by unrelated code, and wrapping
// them would have meant touching all of it. Grouping at load touches
// nothing.
//
// Folding sets `display: none` and unfolding sets `display: ""` --
// never a concrete value -- so an element that is ALSO `hidden` by its
// own logic (`#textWrap`, `#previewGap`) goes back to obeying that
// attribute rather than being forced visible by this.
// ---------------------------------------------------------------------------
const FOLD_KEY = "xenon.viewer.folded.2";
let foldedSections = new Set();
/// False until this browser has a remembered set of its own: the panel
/// then opens with every section folded -- a short list of headings to
/// choose from, not sixty controls at once.
let foldsRemembered = false;

try {
  const saved = localStorage.getItem(FOLD_KEY);
  if (saved) { foldedSections = new Set(JSON.parse(saved)); foldsRemembered = true; }
} catch (e) {
  // A private window, blocked site data, or a value someone else
  // wrote. The panel works unfolded; remembering is a convenience.
}

function sectionKey(h2) {
  const panel = h2.closest("[data-panel]");
  return (panel ? panel.dataset.panel : "x") + ":" + h2.textContent.trim();
}

/// Every element between `h2` and the next heading beside it.
function sectionBody(h2) {
  const out = [];
  let node = h2.nextElementSibling;
  while (node && node.tagName !== "H2") {
    out.push(node);
    node = node.nextElementSibling;
  }
  return out;
}

function applyFold(h2) {
  const folded = foldedSections.has(sectionKey(h2));
  h2.classList.toggle("folded", folded);
  h2.setAttribute("aria-expanded", folded ? "false" : "true");
  for (const el of sectionBody(h2)) el.style.display = folded ? "none" : "";
}

function paintFoldCount() {
  const all = [...document.querySelectorAll("#edit h2")];
  const n = all.filter((h2) => foldedSections.has(sectionKey(h2))).length;
  $("foldCount").textContent = n === 0 ? "" : `${n} folded`;
  $("foldAll").disabled = n === all.length;
  $("unfoldAll").disabled = n === 0;
}

function saveFolds() {
  try {
    localStorage.setItem(FOLD_KEY, JSON.stringify([...foldedSections]));
  } catch (e) { /* see the read above */ }
}

function setFold(h2, folded) {
  const key = sectionKey(h2);
  if (folded) foldedSections.add(key);
  else foldedSections.delete(key);
  applyFold(h2);
}

/// Send what has been typed and read the shape again, so that a dropdown
/// opened in the middle of typing lists the text as it now is.
async function panelCatchesUp() {
  const t = typing;
  if (!t) return;
  t.value = typeValue();
  await flushSession(t);
  if (typing === t) await loadShapes();
}

/// Fold every section of `h2`'s dropdown except `h2` itself.
function shutOtherSections(h2) {
  const panel = h2.closest("[data-panel]");
  if (!panel) return;
  for (const other of panel.querySelectorAll("h2")) {
    if (other !== h2 && !foldedSections.has(sectionKey(other))) setFold(other, true);
  }
}

/// A dropdown about to be shown has at most one section open: the first
/// of whichever were left open (an older build let several stay open).
function tidySections(name) {
  const open = [...document.querySelectorAll(`#edit [data-panel="${name}"] h2`)]
    .filter((h2) => !foldedSections.has(sectionKey(h2)));
  if (open.length > 1) shutOtherSections(open[0]);
}

function initFolding() {
  if (!foldsRemembered) {
    for (const h2 of document.querySelectorAll("#edit h2")) foldedSections.add(sectionKey(h2));
  }
  for (const h2 of document.querySelectorAll("#edit h2")) {
    h2.tabIndex = 0;
    h2.setAttribute("role", "button");
    h2.addEventListener("click", () => {
      const opening = foldedSections.has(sectionKey(h2));
      // One section open at a time: a dropdown is a menu, and opening one
      // row shuts the row that was open, so the list stays short.
      if (opening) shutOtherSections(h2);
      setFold(h2, !opening);
      saveFolds();
      paintFoldCount();
      if (opening) h2.scrollIntoView({ block: "nearest" });
    });
    h2.addEventListener("keydown", (e) => {
      if (e.key === "Enter" || e.key === " ") { e.preventDefault(); h2.click(); }
    });
    applyFold(h2);
  }
  paintFoldCount();
}

$("foldAll").addEventListener("click", () => {
  for (const h2 of document.querySelectorAll("#edit h2")) setFold(h2, true);
  saveFolds();
  paintFoldCount();
});
$("unfoldAll").addEventListener("click", () => {
  for (const h2 of document.querySelectorAll("#edit h2")) setFold(h2, false);
  saveFolds();
  paintFoldCount();
});
dressIcons();
initFolding();

