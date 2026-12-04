// --- "Click to add ..." ---------------------------------------------------------
//
// A box that came with the slide's layout and has nothing in it yet is
// nothing in the engine's picture: no outline, no words. So that it can be
// seen, and says what it is for, the editor lays a prompt over it -- a
// dashed outline and "Click to add title" -- in the size, colour and place
// the engine says text typed there will have (`text_boxes`, in the answer
// to `/api/shapes`). One click on it starts the typing.
//
// The prompt is editor chrome, like the selection frame: it is never in
// the engine's picture, so never in a thumbnail, the slide show or a saved
// file. An empty box does not show there at all.

/// What each kind of empty box says, and what a person would call it.
const PROMPT_WORDS = {
  title: "Click to add title", subtitle: "Click to add subtitle",
  text: "Click to add text", picture: "Click to add a picture",
};
const PROMPT_NAMES = { title: "Title box", subtitle: "Subtitle box", text: "Text box", picture: "Picture box" };
/// The kind of prompt each type of placeholder gets. A type that is not
/// here -- a date, a footer, a slide number, a chart -- gets none.
const PROMPT_KIND = {
  title: "title", ctrTitle: "title", subTitle: "subtitle", body: "text", obj: "text", pic: "picture",
};

/// The kind of prompt shape `s` shows: it is one of the slide's own
/// placeholders and nothing has been put in it. Null for everything else.
function promptKind(s) {
  if (!s || s.depth !== 0 || s.kind !== "sp" || !s.info || s.info.hidden) return null;
  const ph = s.info.placeholder;
  if (!ph || s.info.has_text) return null;
  // A placeholder of no type at all is "anything": text, here.
  return ph.type ? PROMPT_KIND[ph.type] || null : "text";
}

/// Whether something lies over the empty box `s`: a shape in front of it
/// on the slide whose box crosses its own. Other empty boxes do not count
/// -- nothing of them is drawn. The prompt is chrome over the engine's
/// picture, so it cannot be drawn UNDER what is in front of the box; it
/// used to be written across a table or a picture put there.
function promptCovered(s) {
  const a = slideBox(s);
  if (!a) return false;
  for (let i = slideShapes.indexOf(s) + 1; i < slideShapes.length; i++) {
    const over = slideShapes[i];
    if (over.depth !== 0 || promptKind(over) || (over.info && over.info.hidden)) continue;
    const b = slideBox(over);
    if (b && b.x < a.x + a.cx && b.x + b.cx > a.x && b.y < a.y + a.cy && b.y + b.cy > a.y) return true;
  }
  return false;
}

/// The colour a prompt is written in: the colour text typed in `s` will
/// have (`hex`) -- or, where that would be lost against what the slide
/// shows behind the box, whichever of dark and light can be read there.
function promptInk(s, hex) {
  const ink = hex || "000000";
  const behind = colourBehind(s);
  if (behind && Math.abs(hexLuma(behind) - hexLuma(ink)) < 0.25) {
    return hexLuma(behind) > 0.5 ? "26232E" : "F4F2FA";
  }
  return ink;
}

/// How large one point of the slide is on the screen, kept on the overlay
/// as `--pt`: a prompt's words are the size the text will be, at whatever
/// size the slide is shown.
function noteSlideScale() {
  const ov = $("overlay");
  const w = ov ? ov.clientWidth : 0;
  if (w > 0 && slideCx > 0) ov.style.setProperty("--pt", (w * 12700 / slideCx).toFixed(4) + "px");
}

/// The prompt of shape `s`, a box of kind `kind`: built, not yet shown.
/// `key` is everything it was built from, so it is built again only when
/// one of those changes.
function promptNode(s, kind, key) {
  const box = s.box || {};
  const look = box.typed || {};
  const say = textNode("div", "phSay", "");
  say.dataset.key = key;
  if (kind === "picture") {
    say.classList.add("pic");
    const pick = textNode("span", "phPick", "");
    pick.append(icon("picture"), PROMPT_WORDS.picture);
    say.append(pick);
    return say;
  }
  // Where the text will sit in its box, and how its first line will look.
  say.style.justifyContent = { ctr: "center", b: "flex-end" }[box.anchor] || "flex-start";
  const line = textNode("div", "phLine", PROMPT_WORDS[kind]);
  line.style.fontSize = `calc(var(--pt, 1px) * ${(look.sz_centipt || 1800) / 100})`;
  line.style.textAlign = ECMA_ALIGN[look.align] || "left";
  line.style.fontFamily = previewFace(look.typeface);
  const bullet = look.bullet && look.bullet !== "none" ? look.bullet : null;
  if (bullet) {
    line.classList.add("bul");
    line.dataset.mark = bullet.auto_num ? numberMark(bullet.auto_num, 1) : bulletMark(bullet.char);
  }
  say.append(line);
  return say;
}

/// Show a prompt in every empty box of the slide, and take away the
/// prompt of a box that has something in it now or is being typed in.
function paintPrompts() {
  const ov = $("overlay");
  if (!ov) return;
  let shown = false;
  for (const d of ov.querySelectorAll(":scope > .hit")) {
    const s = slideShapes.find((x) => x.id === d.dataset.id);
    const asks = typing && typing.id === d.dataset.id ? null : promptKind(s);
    // An empty box with something over it keeps quiet: its prompt would
    // be written across whatever that is.
    const kind = asks && !promptCovered(s) ? asks : null;
    const old = d.querySelector(":scope > .phSay");
    d.classList.toggle("ph", !!kind);
    if (!kind) {
      if (old) old.remove();
      d.style.removeProperty("--ph-ink");
      d.style.removeProperty("--ph-edge");
      continue;
    }
    shown = true;
    const ink = promptInk(s, s.box && s.box.typed ? s.box.typed.color : null);
    const n = parseInt(ink, 16);
    d.style.setProperty("--ph-ink", "#" + ink);
    d.style.setProperty("--ph-edge", `rgba(${(n >> 16) & 255}, ${(n >> 8) & 255}, ${n & 255}, .5)`);
    const key = kind + JSON.stringify(s.box || null);
    if (old && old.dataset.key === key) continue;
    if (old) old.replaceWith(promptNode(s, kind, key));
    else d.append(promptNode(s, kind, key));
  }
  if (shown) noteSlideScale();
}

/// Whether the press at (`clientX`, `clientY`) was on the button in the
/// middle of the empty picture box `id`. The rest of that box is a box
/// like any other: pressed, it is selected, and can be moved or deleted.
function onPictureButton(id, clientX, clientY) {
  const pick = $("overlay").querySelector(`.hit[data-id="${id}"] .phPick`);
  if (!pick) return false;
  const r = pick.getBoundingClientRect();
  return clientX >= r.left && clientX <= r.right && clientY >= r.top && clientY <= r.bottom;
}

/// A click on shape `s`, at (`clientX`, `clientY`): when `s` is an empty
/// box, what its prompt promised. True when the click was the prompt's to
/// answer, so nothing else is to be done with it.
function answerPrompt(s, clientX, clientY) {
  const kind = promptKind(s);
  if (!kind) return false;
  if (kind !== "picture") startTyping(s.id, { say: true });
  // A picture box is not typed in. Its button asks for the picture; the
  // rest of it is a box like any other, to select, move or delete.
  else if (onPictureButton(s.id, clientX, clientY)) choosePictureFor(s.id);
  return true;
}

/// The empty picture box under the pointer, if there is one: a picture
/// dropped there is for that box.
function pictureBoxAt(e) {
  const at = slideFraction(e);
  const px = at.x * slideCx, py = at.y * slideCy;
  // Later in the list is nearer the front.
  for (let i = slideShapes.length - 1; i >= 0; i--) {
    const b = promptKind(slideShapes[i]) === "picture" ? boxOf(slideShapes[i].id) : null;
    if (!b) continue;
    const mid = centreOf(b);
    // The point in the box's own axes: the box may be turned.
    const p = turned(px - mid.x, py - mid.y, -b.deg);
    if (Math.abs(p.x) <= b.ext.cx / 2 && Math.abs(p.y) <= b.ext.cy / 2) return b.id;
  }
  return null;
}
