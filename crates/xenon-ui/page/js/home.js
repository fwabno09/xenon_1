// ---------------------------------------------------------------------------
// Start screen.
//
// Shown whenever no deck is open, and hidden the moment one is. It is a
// fixed overlay rather than a state of the stage: with nothing open there
// is no slide to frame, and an editor chrome wrapped around emptiness
// reads as something broken rather than as a place to begin.
//
// Both choices end in the same place. "Open" goes through /api/open and
// "Create" through /api/new, and after either the page is driven entirely
// by /api/deck -- so the editing surface is a property of having a
// document open, not of how it was opened.
// ---------------------------------------------------------------------------
function showStart(on) {
  $("start").hidden = !on;
  // Leaving the home page ends any wait for a download: whatever arrives
  // later must not replace the presentation the user has since opened.
  if (!on) stopGoogleWatch();
  if (on) {
    $("startErr").hidden = true;
    document.title = "Xenon";
    // The list is the server's, asked fresh every time the page is shown:
    // a file opened a moment ago must already be at the front of it.
    loadRecents();
    // Focus the primary action, so Enter or Space starts the common path.
    $("startOpen").focus();
  }
}

// ---------------------------------------------------------------------------
// Recent presentations.
//
// The server keeps the list (/api/recent) and the small picture of each
// file's first slide; the page only shows them. A picture is an <img> of
// engine bytes like every other slide here -- stored by the server from a
// render it had already made, never drawn by this page.
// ---------------------------------------------------------------------------

/// "3 days ago", or a date once that stops being the natural way to say it.
function timeAgo(unix) {
  if (!unix) return "";
  const seconds = Math.max(0, Date.now() / 1000 - unix);
  if (seconds < 90) return "just now";
  const minutes = Math.round(seconds / 60);
  if (minutes < 60) return `${minutes} minutes ago`;
  const hours = Math.round(minutes / 60);
  if (hours < 24) return hours === 1 ? "an hour ago" : `${hours} hours ago`;
  const days = Math.round(hours / 24);
  if (days === 1) return "yesterday";
  if (days < 14) return `${days} days ago`;
  return "on " + new Date(unix * 1000).toLocaleDateString(undefined,
    { day: "numeric", month: "short", year: "numeric" });
}

async function loadRecents() {
  try {
    paintRecents(await (await fetch("/api/recent")).json());
  } catch (e) {
    paintRecents({ enabled: true, entries: [] });
  }
}

function paintRecents(data) {
  const entries = data.entries || [];
  $("recentClear").hidden = entries.length === 0;
  $("recentEmpty").hidden = entries.length !== 0;
  $("recentEmpty").textContent = data.enabled === false
    ? "This computer has nowhere for Xenon to keep a list of recent presentations."
    : "Presentations you open or save will appear here.";
  // Someone with a list has been here before.
  const hello = $("startHello");
  if (entries.length) hello.replaceChildren(document.createTextNode("Welcome back"));
  else hello.replaceChildren(document.createTextNode("Welcome to "), textNode("em", null, "Xenon"));
  $("recentGrid").replaceChildren(...entries.map(recentCard));
}

/// A folder, shortened from the MIDDLE: the drive or root and the last two
/// folders are what tell two files apart, and a plain end-ellipsis cuts
/// exactly those off. The full path stays in the card's tooltip.
function shortFolder(folder) {
  const sep = folder.includes("\\") ? "\\" : "/";
  const parts = folder.split(sep).filter((p) => p.length > 0);
  if (parts.length <= 3) return folder;
  const lead = folder.startsWith(sep) ? sep : "";
  return `${lead}${parts[0]}${sep}\u2026${sep}${parts.slice(-2).join(sep)}`;
}

function recentCard(r) {
  const card = document.createElement("div");
  card.className = "recent" + (r.exists ? "" : " gone");

  const open = document.createElement("button");
  open.type = "button";
  open.className = "recentOpen";
  // File names and folders are the user's own text: textContent and
  // attribute values only, never markup.
  open.title = r.path;
  const pic = textNode("span", "pic", "");
  if (r.thumb) {
    const img = document.createElement("img");
    img.alt = "";
    img.loading = "lazy";
    // Named by the entry's key, never by its path. `t` only stops the
    // browser showing an older picture after the file is opened again.
    img.src = `/api/recent/thumb?key=${r.key}&t=${r.opened_unix}`;
    pic.append(img);
  } else {
    pic.append(textNode("span", "initial", (r.name || "?").trim().charAt(0).toUpperCase()));
  }
  const slides = `${r.slides} slide${r.slides === 1 ? "" : "s"}`;
  const meta = textNode("span", "meta", "");
  meta.append(
    textNode("span", "nm", r.name),
    textNode("span", "when", r.exists ? `Opened ${timeAgo(r.opened_unix)} \u00b7 ${slides}` : "File not found"),
    textNode("span", "where", shortFolder(r.folder)));
  open.append(pic, meta);
  open.addEventListener("click", () => openRecent(r));

  const forget = textNode("button", "recentX icOnly", "");
  forget.append(icon("close"));
  forget.type = "button";
  forget.title = "Remove from this list";
  forget.setAttribute("aria-label", `Remove ${r.name} from this list`);
  forget.addEventListener("click", () => forgetRecent(r.key));

  card.append(open, forget);
  return card;
}

async function openRecent(r) {
  if (!r.exists) {
    startError(`${r.name} is no longer at ${r.folder}. It may have been moved, renamed or deleted. `
      + "Use Open a presentation to find it, or remove it from this list.");
    return;
  }
  $("path").value = r.path;
  await openDeck();
}

async function forgetRecent(key) {
  try {
    const res = await fetch("/api/recent/remove", { method: "POST", body: key });
    paintRecents(await res.json());
  } catch (e) {
    startError("Could not update the list: " + e);
  }
}

/// Forgets the LIST. The presentations are files somewhere else and are not
/// touched, which the question says, because "clear" next to a set of
/// documents is otherwise an alarming word.
async function clearRecents() {
  if (await askUser({
    title: "Clear the list of recent presentations?",
    text: "Only the list is cleared. The presentations themselves stay where they are.",
    ok: "Clear list", okIcon: "clear", danger: true,
  }) !== "ok") return;
  try {
    const res = await fetch("/api/recent/clear", { method: "POST" });
    paintRecents(await res.json());
  } catch (e) {
    startError("Could not clear the list: " + e);
  }
}

function startError(message) {
  const box = $("startErr");
  box.hidden = false;
  // Engine/OS text -- textContent, never markup.
  box.textContent = message;
}

