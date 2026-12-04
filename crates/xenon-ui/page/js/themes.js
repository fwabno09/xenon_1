// --- Themes ------------------------------------------------------------------

/// The engine's themes (`/api/themes`), and the id of this deck's own.
let themeList = [];
let themeId = null;
let themeBusy = false;
const THEME_SLOTS = ["dk1", "lt1", "dk2", "lt2", "accent1", "accent2", "accent3"];

/// A colour of this deck's theme, or `plain` when it has none: what is
/// inserted starts in the theme it is being inserted into.
function tone(slot, plain) {
  const theme = themeList.find((t) => t.id === themeId);
  return theme ? theme.colors[THEME_SLOTS.indexOf(slot)] : plain;
}

/// Read which theme the deck has, and whether there is a look to go back
/// to: from `deck`, the server's account of the deck, when the caller
/// already has one.
async function readTheme(deck) {
  try {
    if (!themeList.length) themeList = (await (await fetch("/api/themes")).json()).themes;
    noteTheme(deck || await (await fetch("/api/deck")).json());
  } catch (e) { /* the cards are asked for again when the menu next opens */ }
}

/// Take the deck's theme from the server's account of the deck.
function noteTheme(deck) {
  if (!deck || !deck.open) return;
  themeId = deck.theme || null;
  $("themeBack").hidden = !deck.original_look;
  for (const card of $("themeGrid").children) {
    card.setAttribute("aria-pressed", String(card.dataset.theme === themeId));
  }
}

async function openThemes() {
  const pop = $("themePop");
  const wasOpen = !pop.hidden;
  closePops();
  if (wasOpen) return;
  await readTheme();
  const grid = $("themeGrid");
  if (!grid.children.length) {
    for (const theme of themeList) {
      const card = textNode("button", "themeCard", "");
      card.type = "button";
      card.dataset.theme = theme.id;
      card.setAttribute("aria-pressed", String(theme.id === themeId));
      const picture = document.createElement("img");
      picture.alt = "";
      picture.src = `/api/theme/preview?id=${theme.id}`;
      card.append(picture, textNode("span", "", theme.label));
      card.addEventListener("click", () => applyTheme(theme.id));
      grid.append(card);
    }
  }
  placePop(pop, $("fbThemes"));
}

/// Put a theme on the whole deck, or ("original") take them off again.
async function applyTheme(id) {
  if (themeBusy) return;
  themeBusy = true;
  closePops();
  setStatus(id === "original" ? "Putting the original look back\u2026" : "Applying the theme\u2026");
  try {
    if (typing || cellTyping || typingStop) await stopTyping();
    if (await postEdit({ ops: [{ set_theme: { id } }] }, "set_theme")) {
      await readTheme();
      const theme = themeList.find((t) => t.id === id);
      setStatus(theme
        ? `${theme.label} is on every slide. To undo it: Themes, Back to the original look`
        : "The original look is back, with your edits kept");
    }
  } finally {
    themeBusy = false;
  }
}

