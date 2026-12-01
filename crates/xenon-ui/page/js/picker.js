// ===========================================================================
// File picker: "open any deck on this machine" without knowing its path.
//
// Every row here comes from /api/browse, which lists names only. The page
// never reads a file itself -- opening still goes through /api/open, which
// still goes through Engine::open.
// ===========================================================================
let pickCwd = "";

function openPicker() {
  $("picker").hidden = false;
  $("pickPath").value = $("path").value;
  // Start where the current deck lives, so "open the one next to this one"
  // is one click rather than a re-navigation.
  const here = $("path").value.trim();
  const cut = Math.max(here.lastIndexOf("/"), here.lastIndexOf("\\"));
  browseTo(cut > 0 ? here.slice(0, cut) : pickCwd);
}

function closePicker() {
  $("picker").hidden = true;
}

async function browseTo(dir) {
  const url = "/api/browse" + (dir ? "?path=" + encodeURIComponent(dir) : "");
  let data;
  try {
    data = await (await fetch(url)).json();
  } catch (e) {
    $("pickErr").hidden = false;
    $("pickErr").textContent = "Could not list this folder: " + e;
    return;
  }
  pickCwd = data.path || "";
  $("pickUp").disabled = !data.parent;
  $("pickUp").dataset.to = data.parent || "";

  const roots = $("rootRow");
  roots.replaceChildren(...(data.roots || []).map((r) => {
    const b = textNode("button", null, r.label);
    const place = r.label.toLowerCase();
    b.prepend(icon(place.includes("desktop") ? "desktop"
      : place.includes("download") ? "download"
      : place.includes("home") ? "house"
      : place.includes(":") ? "drive" : "folder"));
    b.title = r.path;
    b.addEventListener("click", () => browseTo(r.path));
    return b;
  }));

  // Breadcrumbs are split from the server's own canonical path string, so
  // clicking one sends back a prefix of exactly what the server sent us.
  const crumbs = $("crumbs");
  crumbs.replaceChildren();
  if (pickCwd) {
    const sep = pickCwd.includes("\\") ? "\\" : "/";
    const parts = pickCwd.split(sep).filter((p) => p.length > 0);
    let acc = pickCwd.startsWith(sep) ? sep : "";
    parts.forEach((part, i) => {
      acc = i === 0 && acc === "" ? part + sep : acc + part + sep;
      const target = acc;
      const b = textNode("button", null, part);
      b.addEventListener("click", () => browseTo(target));
      crumbs.append(b);
    });
  }

  if (data.error) {
    $("pickErr").hidden = false;
    $("pickErr").textContent = data.error;
  } else {
    $("pickErr").hidden = true;
  }

  const dirs = data.dirs || [];
  const decks = data.decks || [];
  $("fsDirs").replaceChildren(...dirs.map((d) => fsRow("folder", d.name, null, "dir", () => browseTo(d.path))));
  $("fsDecks").replaceChildren(...decks.map((d) =>
    fsRow("deckFile", d.name, humanBytes(d.size), "deck", () => {
      closePicker();
      $("path").value = d.path;
      openDeck();
    })));

  // Presentations in a format the engine does not read (an old .ppt, a
  // Google Slides shortcut). Shown greyed under the ones that will open;
  // choosing one says what it is and what to do about it.
  const others = data.others || [];
  $("fsDecks").append(...others.map((o) => {
    const row = fsRow("blockedFile", o.name, "cannot open", "deck other", () => {
      $("pickErr").hidden = false;
      $("pickErr").textContent = `${o.name}: ${o.why}`;
      $("pickErr").scrollIntoView({ block: "nearest" });
    });
    return row;
  }));

  const bare = pickCwd && dirs.length === 0 && decks.length === 0 && others.length === 0 && !data.error;
  $("fsEmpty").hidden = !bare;
  if (bare) $("fsEmpty").textContent = "No sub-folders and no .pptx/.pptm/.ppsx/.potx files here.";
  if (!pickCwd) {
    $("fsEmpty").hidden = false;
    $("fsEmpty").textContent = "Pick a starting place above, or type a full path below.";
  }
}

function fsRow(kind, name, size, cls, onClick) {
  const li = document.createElement("li");
  const b = document.createElement("button");
  b.className = cls;
  const mark = textNode("span", "ic", "");
  mark.append(icon(kind));
  b.append(mark, textNode("span", "nm", name));
  if (size) b.append(textNode("span", "sz", size));
  b.addEventListener("click", onClick);
  li.append(b);
  return li;
}

function humanBytes(n) {
  if (!Number.isFinite(n)) return "";
  if (n < 1024) return n + " B";
  if (n < 1024 * 1024) return (n / 1024).toFixed(0) + " KB";
  return (n / 1048576).toFixed(1) + " MB";
}

