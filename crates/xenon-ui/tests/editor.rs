//! The editor: the strip, the slide, the format bar, typing, and the
//! controls on them. Each test pins how a feature is built into the page.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use xenon_ui::PAGE;

/// The text of one function of the page's script, by its opening line
/// (`"function showSlide(n) {"`).
fn body(start: &str) -> &'static str {
    xenon_ui::function_body(start).unwrap_or_else(|| panic!("{start} is in the page"))
}

/// **Shapes line up while they are dragged.** A moving shape's edges
/// and middle are held to the slide's edges and middle and to every
/// other shape's, within a few pixels; thin lines show what it lined up
/// with while it is held, and go when it is let go. Alt moves freely.
#[test]
fn shapes_line_up_while_they_are_dragged() {
    for needle in [
        r#"<div id="guides" aria-hidden="true"></div>"#,
        "const GUIDE_SNAP_PX = 6;",
        "  if (!d.mode) snapMove(d);
  paintDrag();",
        "  if (d.alt || slideCx <= 0 || slideCy <= 0) return;",
        "const out = [{ at: 0, by: null }, { at: size / 2, by: null }, { at: size, by: null }];",
        "d.dx += nearestLineUp(before, xs, \"x\", reachX);",
        "  paintFrame();
  paintGuides(d.guides);
}",
        "  if (!d) return;
  paintGuides(null);
  endTurning();",
        "  drag = null;
  paintGuides(null);
  endTurning();",
        "<td>Drag a shape</td>",
    ] {
        assert!(PAGE.contains(needle), "missing: {needle}");
    }
}

/// The editor's direct-manipulation controls exist and are wired to the
/// engine's own ops: the "+" under the slide strip adds a slide, and the
/// draw tools turn a drag on the slide into one `add_shape`.
#[test]
fn the_editor_adds_slides_and_draws_shapes_by_hand() {
    for needed in [
        r#"id="stripAdd""#,
        r#"$("stripAdd").addEventListener("click", addSlide)"#,
        r#"id="drawLayer""#,
        r#"id="toolText""#,
        r#"id="toolRect""#,
        r#"id="toolEllipse""#,
        r#"data-draw="textbox""#,
        r#"$("drawLayer").addEventListener("pointerdown", drawStart)"#,
        r#"$("drawLayer").addEventListener("pointerup", drawEnd)"#,
        "function slideFraction",
    ] {
        assert!(PAGE.contains(needed), "the editor needs {needed}");
    }
    // The rubber band is an outline in the page, never a drawing of the
    // slide: what appears on the slide afterwards is the engine's render.
    let draw = PAGE
        .split("async function drawEnd")
        .nth(1)
        .expect("drawEnd");
    let draw = draw.split("\nfunction ").next().expect("its body");
    assert!(
        draw.contains("{ add_shape: op }"),
        "a drag ends in the engine's add_shape"
    );
}

/// **The everyday editor: a bar, not a panel.** The format bar shows
/// the controls for what is selected and every one of them posts an op
/// the engine already has -- it is a shorter way to say what the panel
/// says, never a second editor. The draw tools live in it, so the
/// earlier test's ids still hold.
#[test]
fn the_format_bar_offers_the_everyday_controls_through_engine_ops() {
    for needed in [
        r#"id="fmtBar""#,
        r#"id="fgSlide""#,
        r#"id="fgShape""#,
        r#"id="fgText""#,
        r#"id="fbFont""#,
        r#"id="fbSz""#,
        r#"id="fbB""#,
        r#"id="fbI""#,
        r#"id="fbU""#,
        r#"id="fbColor""#,
        r#"id="fbHl""#,
        r#"id="fbFill""#,
        r#"id="fbLine""#,
        r#"id="fbBg""#,
        r#"id="fbList""#,
        r#"id="fbDel""#,
        r#"id="fbAlign""#,
        "function syncBar",
        "async function barTargets",
    ] {
        assert!(PAGE.contains(needed), "the format bar needs {needed}");
    }
    // The bar composes ops; it names none the engine lacks. (That every
    // op the page names is real is `the_edit_panel_composes_exactly_
    // the_engines_current_op_set`'s job; this pins that the bar's own
    // verbs are among them.)
    let bar = PAGE
        .split("// --- The format bar ---")
        .nth(1)
        .expect("the bar's script");
    let bar = bar
        .split("// --- Picking, moving and resizing")
        .next()
        .expect("its end");
    for op in ["set_run_style", "set_run_font", "set_slide_background"] {
        assert!(bar.contains(op), "the bar should post {op}");
    }
    // Everything rarer is a dropdown beside the bar's own controls, and
    // nothing opens one on the user's behalf: only its own button and
    // the "e" key. (A Transition button used to open the Slide dropdown
    // as well. It was a second door into the same room, and was taken
    // out on request: transitions are under Slide.)
    assert!(
        PAGE.contains(r#"id="optSlide""#),
        "the options are reached from the bar"
    );
    assert_eq!(
        PAGE.matches("openOptions(").count(),
        3,
        "its definition and two callers"
    );
    assert!(!PAGE.contains("fbTrans") && !PAGE.contains("openTransitionOptions"));
    assert!(
        PAGE.contains("<h2>Transition</h2>"),
        "transitions are still offered, under Slide"
    );
    assert!(!PAGE.contains("if (!editOpen()) toggleEdit();"));
}

/// **Typing on the slide is an input, not a renderer** (VV-INV-1). The
/// field is an editable box laid over the shape. The page builds it
/// from the engine's own report of the text, with text nodes and
/// inline styles and never from markup; all that is ever read back
/// from it is its text, which reaches the document only as ops; a
/// paste arrives as plain text; and the browser's own formatting
/// commands are turned away, so a look can only come from the engine.
/// The picture of the slide, whenever the field is not up, is the
/// engine's.
#[test]
fn typing_on_the_slide_is_a_field_over_the_engines_picture() {
    assert_eq!(
        PAGE.matches(r#"<div id="typeBox" contenteditable="true""#)
            .count(),
        1
    );
    assert_eq!(
        PAGE.matches("contenteditable").count(),
        1,
        "one editable surface in the page, and it is the typing field"
    );
    assert!(PAGE.contains(r#"id="typeLayer""#));
    assert!(!PAGE.contains("<textarea id=\"typeBox\""));

    // Built from the report, piece by piece, as text.
    let blocks = body("function typeBlocksFor(model) {");
    assert!(
        blocks.contains(r#"textNode("span", "", r.text)"#),
        "a run is a text node in a span"
    );
    assert!(body("function fillTypeBox(model, always) {").contains("replaceChildren(...blocks)"));
    // Read back as text, and nothing else.
    assert!(body("function typeValue() {").contains("typeBlocks().map(blockText)"));
    assert!(body("function blockText(node) {").contains("node.textContent"));
    // The browser's own formatting, a drop and a styled paste are refused.
    for needed in [
        r#"if ((e.inputType || "").startsWith("format") || e.inputType === "insertFromDrop") e.preventDefault();"#,
        r#"$("typeBox").addEventListener("drop", (e) => e.preventDefault());"#,
        r#"e.clipboardData.getData("text/plain")"#,
        r#"document.execCommand("insertText", false, "#,
    ] {
        assert!(PAGE.contains(needed), "{needed}");
    }
    assert!(
        !PAGE.contains(r#"getData("text/html")"#),
        "a paste is never read as markup"
    );

    let ops = PAGE.split("function typingOps(").nth(1).expect("typingOps");
    let ops = ops
        .split("// --- The format bar ---")
        .next()
        .expect("its end");
    for op in [
        "insert_paragraph",
        "delete_paragraph",
        "set_run_text",
        "delete_run",
        "insert_run",
    ] {
        assert!(ops.contains(op), "typing should be expressed with {op}");
    }
    // The model is re-read before each commit, and the ops are worked
    // out against it.
    let commit = body("async function commitTyping(t, value) {");
    assert!(
        commit.contains("await fetchTextModel(t.id)"),
        "ops are computed against the engine's text"
    );
    assert!(commit.contains("typingOps(t.id, model, value"));
}

/// **An edit redraws in place: nothing goes blank and nothing fades.**
/// Reported: "whenever I make changes to anything like a textbox or
/// image the slide like blinks when I click off and all of the slides
/// on the left seem to do the same". Three things did it, and each is
/// pinned shut here:
///
/// - the slide replayed its fade-up animation every time it was drawn,
///   including when it was the same slide drawn again after an edit;
/// - every edit forgot ALL the thumbnails, so each went back to a
///   placeholder and was fetched again;
/// - the strip rebuilt every row on every repaint, and a thumbnail
///   faded in whenever its element was created.
///
/// Now the same slide drawn again is decoded first and swapped in with
/// no animation; an edit marks only the slides whose parts it changed
/// as out of date, and those keep their old picture until the new one
/// arrives; rows are kept from one repaint to the next; and a
/// thumbnail fades in only where there was no picture before.
#[test]
fn an_edit_redraws_in_place_without_a_blink() {
    // The slide: turned to, it fades up; drawn again, it does not.
    let show = body("async function showSlide(n) {");
    assert!(show.contains("const refresh = !movedSlide && !img.hidden && !!img.dataset.url;"));
    let fade = show
        .find(r#"img.classList.add("in");"#)
        .expect("the fade-up");
    let guard = show
        .find("if (!refresh) {\n      // Restart the fade-up")
        .expect("guarded by !refresh");
    assert!(
        guard < fade,
        "the fade is only for a slide that was turned to"
    );
    assert_eq!(show.matches(r#"img.classList.add("in");"#).count(), 1);
    assert!(
        show.contains(
            "await Promise.race([ready.decode(), new Promise((go) => setTimeout(go, 300))]);"
        ),
        "the new picture is ready before it is shown, and an unpainted page cannot stall the edit"
    );
    // The old picture is not given up before the new one is on screen.
    assert!(!show.contains("if (img.dataset.url) URL.revokeObjectURL(img.dataset.url);"));
    assert!(show.contains(
        r#"if (old) img.addEventListener("load", () => URL.revokeObjectURL(old), { once: true });"#
    ));

    // An edit: only the slides it changed are out of date.
    let post = body("async function postEdit(txn, label, group) {");
    assert!(
        post.contains("JSON.parse(body).dirty_parts"),
        "read from the engine's own result"
    );
    assert!(post.contains("if (touched && !reshaped) staleThumbs(touched);\n  else dropThumbs();"));
    assert_eq!(
        post.matches("dropThumbs()").count(),
        1,
        "everything is dropped only when it has to be"
    );
    let after = body("async function refreshAfterEdits() {");
    assert!(after.contains("staleThumbs([current]);") && !after.contains("dropThumbs()"));
    // Out of date is not the same as gone: the picture stays in the cache.
    let stale = body("function staleThumbs(indices) {");
    assert!(stale.contains("if (thumbCache.has(i)) thumbStale.add(i);"));
    assert!(!stale.contains("thumbCache.delete") && !stale.contains("revokeObjectURL"));

    // The strip keeps its rows, and a picture is replaced inside its own element.
    let strip = body("function paintStrip() {");
    assert!(strip.contains("kids.push(makeThumb(i, had.get(String(i))));"));
    assert!(
        strip.contains("setChildren(win, kids);")
            && !strip.contains("win.replaceChildren(...kids)")
    );
    let row = body("function makeThumb(i, old) {");
    assert!(row.contains("else if (img.dataset.url !== cached) showThumb(img, cached);"));
    let pump = PAGE
        .split("function pumpThumbs() {")
        .nth(1)
        .expect("pumpThumbs");
    assert!(
        pump.contains("if (img) showThumb(img, url);"),
        "a new picture goes into the element that is there"
    );
    // A fade only where there was no picture.
    assert!(PAGE.contains(".thumb img.fresh { animation: fadeIn"));
    assert!(!PAGE.contains("display: block; border-radius: 4px; animation: fadeIn"));
    assert!(body("function showThumb(img, url) {").contains(r#"img.classList.remove("fresh");"#));
    // The selection outlines are kept in place the same way.
    assert!(body("function paintOverlay() {").contains("setChildren(ov, boxes);"));
}

/// **Up and Down change slides: Down is next, Up is previous.** First
/// asked for the other way round ("up - next slide, down - before
/// slide"), then settled: "flip it so down is next and up is previous"
/// -- which is also the way the strip runs. With a shape selected the
/// arrows still move the shape; in a text field they are the field's
/// own; in the slide show they page the same way.
#[test]
fn down_is_the_next_slide_and_up_the_previous() {
    assert!(PAGE.contains(
        r#"case "ArrowRight": case "ArrowDown": case "PageDown": showSlide(current + 1); break;"#
    ));
    assert!(PAGE.contains(
        r#"case "ArrowLeft":  case "ArrowUp":   case "PageUp":   showSlide(current - 1); break;"#
    ));
    // The slide show pages the same way round.
    assert!(PAGE.contains(
        r#"case "ArrowRight": case "ArrowDown": case "PageDown": case " ": case "Enter": presentNext(); break;"#
    ));
    assert!(PAGE.contains(r#"case "ArrowLeft": case "ArrowUp": case "PageUp": case "Backspace":"#));
    // A selected shape takes the arrows first, and a field before that.
    let keys = body("function keyEditor(e) {");
    let field = keys
        .find("e.target.isContentEditable) return true;")
        .expect("fields keep their keys");
    let nudge = keys
        .find(r#"if (selectedId && e.key.startsWith("Arrow")) {"#)
        .expect("a selected shape is moved");
    let page = keys
        .find("if (keyShortcut(e, tag)) e.preventDefault();")
        .expect("then the keys pressed on their own");
    assert!(field < nudge && nudge < page);
    assert!(
        body("function keyShortcut(e, tag) {").contains(
            r#"case "ArrowRight": case "ArrowDown": case "PageDown": showSlide(current + 1);"#
        ),
        "of which paging is one"
    );
    // And the help says so.
    assert!(PAGE.contains("<td>Previous / next slide (with nothing selected)</td>"));
}

/// **The slide does not change size when something is selected or
/// typed in.** Reported: "whenever I click on a text box it adjusts the
/// slide to be smaller, then when I click on it again to type the slide
/// gets bigger ... I need it so that the slide does not change size
/// whenever I click on something to edit it". The format bar wrapped
/// onto a second row when a selection's controls did not fit, and the
/// slide gave up that row's height. Measured before the fix in a 990px
/// window: 44px with nothing selected, 77px with a text box selected,
/// 44px while typing. The bar is now one row of a fixed height that
/// never wraps; what does not fit scrolls sideways.
#[test]
fn the_format_bar_is_one_fixed_row_so_the_slide_never_changes_size() {
    let css = PAGE.split("  #fmtBar {\n").nth(1).expect("the bar's rule");
    let css = css.split('}').next().expect("a closed rule");
    assert!(css.contains("flex-wrap: nowrap;"), "{css}");
    assert!(
        css.contains("height: 58px; box-sizing: border-box;"),
        "a fixed height, not a minimum: {css}"
    );
    assert!(!css.contains("min-height"), "{css}");
    assert!(
        css.contains("overflow-x: auto; overflow-y: hidden;"),
        "too much scrolls, it does not grow: {css}"
    );
    assert!(
        PAGE.contains("#fmtBar > * { flex: none; }"),
        "controls keep their size rather than squash"
    );
    assert!(
        !PAGE.contains("flex-wrap: wrap;\n    padding: 5px 12px"),
        "the wrapping rule is gone"
    );
    // The wheel reaches what is off the edge, and the edge says there is more.
    assert!(PAGE.contains(r#"$("fmtBar").addEventListener("wheel", (e) => {"#));
    assert!(PAGE.contains("function paintBarEdges() {"));
    let sync = PAGE.split("function syncBar() {").nth(1).expect("syncBar");
    assert!(sync
        .split(
            "
}
"
        )
        .next()
        .expect("its body")
        .contains("setTimeout(paintBarEdges, 0);"));
}

/// **The whole slide is in view in any window.** What it may be tall
/// is the stage less the arrows under it: "100%" left those out, and
/// in a short window the slide's top went behind the bar.
#[test]
fn the_slide_leaves_room_for_the_arrows_under_it() {
    assert!(PAGE.contains("container-type: size;"));
    assert!(PAGE.contains("max-height: max(80px, calc(100cqh - 52px));"));
}

/// **Almost every feature has an icon.** Every named button wears one
/// (or a letter that is its picture: B, I, U, the A of text colour),
/// and every icon that is asked for is in the set.
#[test]
fn every_button_and_menu_choice_has_an_icon_that_exists() {
    let have = |name: &str| PAGE.contains(&format!(r#"data-i="{name}""#));
    let table = |start: &str| {
        let rest = PAGE.split(start).nth(1).expect("the table");
        rest.split("\n};").next().expect("its end")
    };
    let mut asked: Vec<&str> = Vec::new();
    for start in ["const ICON_FOR = {", "const HEAD_ICON = {"] {
        for piece in table(start).split("': \"").skip(1) {
            asked.push(piece.split('"').next().expect("a name"));
        }
    }
    for piece in PAGE.split(", ic: \"").skip(1) {
        asked.push(piece.split('"').next().expect("a name"));
    }
    assert!(asked.len() > 150, "found {}", asked.len());
    for name in asked {
        assert!(have(name), "no icon called {name}");
    }
    for at in 1..=7 {
        assert!(have(&format!("weight{at}")), "line weight {at}");
    }

    let wears = table("const ICON_FOR = {");
    // These are their own picture.
    let own = [
        "homeBtn",
        "fbB",
        "fbI",
        "fbU",
        "fbColor",
        "fbAlign",
        "styB",
        "styI",
        "styU",
        "startOpen",
        "startNew",
        "toolRect",
        "toolEllipse",
    ];
    let markup = PAGE.split("<script>").next().expect("the markup");
    for button in markup.split("<button").skip(1) {
        let tag = button.split('>').next().expect("a tag");
        let Some(id) = tag
            .split(" id=\"")
            .nth(1)
            .and_then(|rest| rest.split('"').next())
        else {
            continue;
        };
        assert!(
            own.contains(&id) || wears.contains(&format!("'#{id}'")),
            "{id} has no icon"
        );
    }

    // Every choice of the text dropdowns, too.
    let menus = PAGE
        .split("function openListMenu() {")
        .nth(1)
        .expect("the menus");
    let menus = menus.split("\n/// ").next().expect("their end");
    for line in menus
        .lines()
        .filter(|l| l.trim_start().starts_with("[\"") || l.contains(", false, [["))
    {
        for choice in line.split("), \"").skip(1) {
            let name = choice.split('"').next().expect("a name");
            assert!(have(name), "no icon called {name}");
        }
    }
}

/// **A dropdown's sections are rows to press, and its button is never
/// dead.** Reported as "shape and text dropdowns are grey and not
/// working": the Shape and Text buttons were disabled until something
/// was selected, and when they did open, what they showed was a list
/// of small grey capitals -- section headings styled for a long panel,
/// which in a dropdown read as disabled items. The buttons now always
/// open (with nothing selected, onto a line saying so), and the
/// headings are menu rows that open one at a time.
#[test]
fn a_dropdowns_sections_are_menu_rows_and_its_button_always_opens() {
    let sync = PAGE.split("function syncBar() {").nth(1).expect("syncBar");
    let sync = sync.split("\n}\n").next().expect("its body");
    assert!(
        !sync.contains(".disabled"),
        "no bar button is greyed out by the selection"
    );
    assert!(!sync.contains("closeOptions()"), "and none shuts itself");
    assert!(PAGE.contains(r#"<div id="noSel" class="hint">Nothing is selected."#));

    let css = PAGE.split("  #edit h2 {").nth(1).expect("the row's rule");
    let css = css.split('}').next().expect("a closed rule");
    assert!(
        css.contains("color: var(--ink);"),
        "as bright as any menu row: {css}"
    );
    assert!(
        !css.contains("uppercase") && !css.contains("--ink-dim"),
        "not a dim heading: {css}"
    );
    assert!(
        PAGE.contains("#edit h2:hover { background:"),
        "a row answers the pointer"
    );

    // One section open at a time.
    let click = PAGE
        .split("function initFolding() {")
        .nth(1)
        .expect("initFolding");
    let click = click.split("\n}\n").next().expect("its body");
    assert!(click.contains("if (opening) shutOtherSections(h2);"));
    let open = PAGE
        .split("function openOptions(name) {")
        .nth(1)
        .expect("openOptions");
    assert!(open
        .split("\n}\n")
        .next()
        .expect("its body")
        .contains("tidySections(name);"));
}

/// Every colour control opens the same palette: a grid of common
/// colours, and the exact-value entry the panel has always had.
#[test]
fn every_colour_control_opens_the_one_palette() {
    for needed in [
        r#"id="palette""#,
        r#"id="palGrid""#,
        r#"id="palHex""#,
        r#"id="palNative" type="color""#,
        "function openPalette",
        "const PAL_GREYS",
        "const PAL_VIVID",
    ] {
        assert!(PAGE.contains(needed), "the palette needs {needed}");
    }
    // The seven colour boxes of the panel are all wired to it.
    let fields = PAGE
        .split("const COLOUR_FIELDS = {")
        .nth(1)
        .expect("the field table");
    let fields = fields.split("};").next().expect("a closed table");
    for id in [
        "bgHex", "fillHex", "gradTo", "lnHex", "txHex", "tHl", "pBulClr",
    ] {
        assert!(fields.contains(id), "{id} should open the palette");
        assert!(
            PAGE.contains(&format!(r#"id="{id}""#)),
            "{id} is a real box"
        );
    }
    // No other colour box exists that was left out.
    assert_eq!(
        PAGE.matches(r#"placeholder="RRGGBB""#).count(),
        8,
        "seven boxes and the palette's own"
    );
}

/// **Copy, cut, paste and several shapes at once.** A cut is carried out
/// when it is pasted, as one transaction; a paste onto another slide is
/// the engine's own `duplicate_shape` with a destination; and nothing
/// here keeps a copy of document content in the page.
#[test]
fn the_clipboard_is_made_of_engine_ops_and_holds_only_ids() {
    for needed in [
        "function copySelection",
        "async function pasteClip",
        "async function pasteSlide",
        "function selectAllShapes",
        "function marqueeStart",
        r#"id="fbEdit""#,
        r#"id="marquee""#,
        "duplicate_shape: { target, slide: current }",
        "reorder_slide",
        "duplicate_slide",
    ] {
        assert!(PAGE.contains(needed), "the clipboard needs {needed}");
    }
    // What is remembered is which shapes or which slide -- ids -- never
    // their markup, and never through the system clipboard, which would
    // be document content leaving the page by a route nothing audits.
    assert!(
        !PAGE.contains("navigator.clipboard"),
        "no system clipboard access"
    );
    let copy = PAGE
        .split("function copySelection(cut) {")
        .nth(1)
        .expect("copySelection");
    let copy = copy.split("\n}\n").next().expect("its body");
    assert!(copy.contains(r#"kind: "shapes", ids"#) && copy.contains(r#"kind: "slide", id:"#));
    // A cut on another slide is copies plus deletes in ONE transaction.
    let paste = PAGE
        .split("async function pasteClipNow() {")
        .nth(1)
        .expect("pasteClip");
    let paste = paste.split("\n}\n").next().expect("its body");
    assert!(paste.contains("delete_shape") && paste.matches("postEdit(").count() == 1);
}

/// A transition control applies when it is changed and the slide plays
/// the result -- a direction that waited for a second button read, to
/// anyone who did not press it, as a control that did nothing.
#[test]
fn a_transition_applies_as_it_is_chosen_and_is_shown() {
    assert!(PAGE.contains(r#"for (const id of ["trDir", "trSpeed", "trBlack"]) $(id).addEventListener("change", applyTransitionNow);"#));
    assert!(PAGE.contains("function previewTransition"));
    assert!(
        !PAGE.contains(r#"id="applyAdvance""#),
        "no second button to forget"
    );
    // The preview moves the engine's own picture; it draws nothing.
    let preview = PAGE
        .split("function previewTransition(t) {")
        .nth(1)
        .expect("previewTransition");
    let preview = preview.split("\n}\n").next().expect("its body");
    assert!(preview.contains(r#"$("slide")"#) && preview.contains(".animate("));
    // Every direction the menu offers is one the engine accepts.
    for dir in [
        "up",
        "left",
        "down",
        "right",
        "horizontal_out",
        "horizontal_in",
        "vertical_out",
        "vertical_in",
    ] {
        assert!(
            PAGE.contains(&format!(r#"["{dir}", "#)),
            "direction {dir} is offered"
        );
    }
}

/// **Formatting reaches exactly the selected characters.** With text
/// selected in the typing field, a run the selection only partly covers
/// is split by the engine first and the style applied to the piece --
/// splits and styles in ONE transaction, so a refusal leaves no run
/// cut in two for nothing. And the six controls most used on text are
/// shown again at the box being typed in, wired to the bar's own
/// functions rather than to copies of them.
#[test]
fn formatting_applies_to_the_selected_text_and_is_offered_at_the_text() {
    let range = PAGE
        .split("function rangeTargets(")
        .nth(1)
        .expect("rangeTargets");
    let range = range.split("\n}\n").next().expect("its body");
    assert!(
        range.contains("split_run"),
        "a partly covered run is split, not styled whole"
    );
    // The last selected run is cut before the first, and the keys allow
    // for the shift cutting the first one causes.
    let last = range
        .find("last.b < last.r.text.length")
        .expect("the last run's cut");
    let first = range.find("first.a > 0").expect("the first run's cut");
    assert!(
        last < first,
        "cut the last run first: cutting the first renumbers the rest"
    );
    assert!(range.contains("h.ri + shift"));
    // Counted in characters, the unit the op takes -- not UTF-16 units.
    assert!(range.contains("[...text.slice(0, n)].length"));

    // One transaction: the splits ride in front of the style ops.
    for body in ["async function barRuns(", "async function barToggle("] {
        let f = PAGE.split(body).nth(1).expect("the function");
        let f = f.split("\n}\n").next().expect("its body");
        assert!(
            f.contains("...t.pre"),
            "{body} must post the splits with its ops"
        );
        assert_eq!(f.matches("textEdit(").count(), 1, "{body} posts once");
    }
}

/// **No panel on the right.** Asked for directly: the panel "takes up
/// too much space", so "no more options button -- just have all of the
/// tabs within it at the top with a dropdown of all of the features
/// within the tab". Slide, Shape and Text are three buttons on the bar;
/// each opens the same sections that tab held, as a dropdown fixed over
/// the page, so the slide keeps all its room. Everything the tabs had
/// is reachable again; nothing is parked.
#[test]
fn the_three_tabs_are_dropdowns_on_the_bar_and_there_is_no_side_panel() {
    for (id, opt) in [
        ("optSlide", "slide"),
        ("optShape", "shape"),
        ("optText", "text"),
    ] {
        assert_eq!(
            PAGE.matches(&format!(
                r#"<button id="{id}" class="fb optBtn" type="button" data-opt="{opt}""#
            ))
            .count(),
            1,
            "{id}"
        );
    }
    assert!(!PAGE.contains("More options") && !PAGE.contains("Slide options"));
    assert!(!PAGE.contains("editBtn"), "the panel's own button is gone");
    assert!(!PAGE.contains("parked"), "nothing is parked");
    // The sections live where they did; what holds them is positioned
    // over the page instead of beside the stage.
    let css = PAGE
        .split("  #edit {")
        .nth(1)
        .expect("the options' own rule");
    let css = css.split('}').next().expect("a closed rule");
    assert!(
        css.contains("position: fixed"),
        "a dropdown floats; it does not take room: {css}"
    );
    assert!(
        !css.contains("flex: none"),
        "it is no longer a column of the layout"
    );
    for section in [
        "<h2>This slide</h2>",
        "<h2>Transition</h2>",
        "<h2>Position &amp; size</h2>",
        "<h2>Fill</h2>",
        "<h2>Arrange</h2>",
        "<h2>Run style</h2>",
        "<h2>Paragraph</h2>",
        "<h2>Text box</h2>",
    ] {
        assert!(PAGE.contains(section), "{section} is still offered");
    }
    // One opener, one closer; a press anywhere else shuts it.
    let open = PAGE
        .split("function openOptions(name) {")
        .nth(1)
        .expect("openOptions");
    let open = open.split("\n}\n").next().expect("its body");
    assert!(open.contains("showTab(name);") && open.contains("panel.style.maxHeight"));
    assert!(PAGE.contains(
        r##"if (optionsOpen && !e.target.closest("#edit, .optBtn, #palette, #menu")) closeOptions();"##
    ));
    assert!(PAGE.contains(
        r#"for (const b of document.querySelectorAll(".optBtn")) {
  b.addEventListener("click", () => openOptions(b.dataset.opt));"#
    ));
}

/// **What is typed keeps its look while it is typed, and typing never
/// stalls.** Reported in so many words: "while I am ACTIVELY typing in
/// a text box any sort of edits like color or bullet points get removed
/// but once I stop typing it reverts back and does this weird freeze
/// each time". Both had one cause. The field was a plain text box,
/// which can show no formatting; to let the formatting be seen at all,
/// every pause had the engine draw the slide again underneath it --
/// the stall -- and the next keystroke covered it up again.
///
/// Now the field itself is dressed from the engine's report (size,
/// weight, slant, underline, strikethrough, colour, font, alignment,
/// bullets); what is typed and what is formatted go to the engine
/// without a redraw; and the slide is drawn once, when the typing
/// ends. A new line takes the bullet and the font of the line above.
#[test]
fn text_keeps_its_look_while_typed_and_the_slide_is_drawn_once_at_the_end() {
    let dress = body("function dressText(el, props, unit, face, decorate) {");
    for needed in [
        "el.style.fontSize",
        "el.style.fontWeight",
        "el.style.fontStyle",
        "el.style.color",
        "el.style.fontFamily",
        r#"lines.push("underline")"#,
        r#"lines.push("line-through")"#,
    ] {
        assert!(dress.contains(needed), "the field shows {needed}");
    }
    let blocks = body("function typeBlocksFor(model) {");
    assert!(blocks.contains("line.style.textAlign"), "alignment");
    assert!(
        blocks.contains("p.bullet") && blocks.contains("bulletMark(bullet.char)"),
        "bullets"
    );
    assert!(
        blocks.contains("r.typeface || face"),
        "each run in its own font"
    );

    // Typing and formatting reach the engine without the slide being
    // drawn again...
    let commit = body("async function commitTyping(t, value) {");
    assert!(commit.contains(r#"await sendTxn(ops, "set_run_text", t.group)"#));
    let flush = body("function flushSession(t) {");
    for quiet in [commit, flush] {
        for redraw in ["postEdit(", "showSlide(", "refreshAfterEdits("] {
            assert!(
                !quiet.contains(redraw),
                "a commit of typing must not {redraw}"
            );
        }
    }
    let edit = body("async function textEdit(ops, label) {");
    assert!(
        edit.contains("if (!t) return postEdit({ ops }, label);"),
        "not typing: the usual redraw"
    );
    assert!(
        edit.contains("await sendTxn(ops, label, t.group)"),
        "typing: quietly"
    );
    // ...which `sendTxn` really does not do.
    let send = body("async function sendTxn(ops, label, group) {");
    assert!(!send.contains("showSlide(") && !send.contains("loadShapes("));
    // ...and it is drawn once, at the end, before the field goes away.
    let stop = body("async function stopTyping() {");
    assert_eq!(stop.matches("await refreshAfterEdits();").count(), 1);
    let drawn = stop
        .find("await refreshAfterEdits();")
        .expect("the one redraw");
    let hidden = stop
        .find(r#"$("typeLayer").hidden = true;"#)
        .expect("the field is taken away");
    assert!(
        drawn < hidden,
        "the picture is right before the field stops covering it"
    );

    // A commit and a change of formatting take turns on one session.
    assert!(body("function inSession(t, fn) {").contains("t.queue.then(fn)"));
    for job in [
        "async function barRuns(",
        "async function barParas(",
        "async function barToggle(",
        "async function barStrike(",
    ] {
        assert!(
            body(job).contains("await textJob(async () => {"),
            "{job} runs in the session's turn"
        );
    }

    // A new line takes the bullet and the font of the line above it.
    let ops = body("function typingOps(id, model, value, face) {");
    assert!(ops.contains("set_paragraph_bullet: { target: `${id}:p${at}`, bullet }"));
    assert!(ops.contains("set_run_font: { target: `${id}:p${at}:r0`, typeface: font }"));
}

/// **With only a caret, formatting is for what is typed next; with a
/// selection, for the selection; never for the whole box.** Reported:
/// "when I press bold, or any other one of those editing features they
/// apply to all of the text in the textbox, it should only be applied
/// to what's highlighted by the user or if the user presses one of the
/// buttons, whatever they type next will have that feature applied".
///
/// The change waits in a pending piece at the caret, dressed as the
/// next letters will look; when the typing is sent, each pending piece
/// that was typed in gets its formatting as ops on exactly those
/// characters. And the highlighter, also reported as not working, is
/// shown: in the field from the engine's report, and on the slide by
/// the engine's renderer.
#[test]
fn with_only_a_caret_formatting_is_for_what_is_typed_next() {
    // Every character-formatting entry point asks the caret first, and
    // only formats existing text when there is a selection to format.
    for (entry, first) in [
        (
            "async function barRuns(op, fieldsFor) {",
            "if (pendAtCaret(op, fieldsFor)) return;",
        ),
        (
            "async function barToggle(field) {",
            r#"if (pendAtCaret("set_run_style", (r) => ({ [field]: !isOn(r) }))) return;"#,
        ),
        (
            "async function barStrike() {",
            r#"if (pendAtCaret("set_run_strike","#,
        ),
    ] {
        let f = body(entry);
        let pend = f
            .find(first)
            .unwrap_or_else(|| panic!("{entry} asks the caret: {first}"));
        let job = f
            .find("await textJob(async () => {")
            .expect("then formats the selection");
        assert!(
            pend < job,
            "{entry}: the caret is asked before any text is touched"
        );
    }
    let pend = body("function pendAtCaret(op, fieldsFor) {");
    assert!(
        pend.contains("if (from !== to) return false;"),
        "a selection is not pending: it is formatted"
    );
    assert!(
        !pend.contains("await "),
        "in place before the keyboard goes back to the field"
    );
    // The whole-box fallback is gone from the character path.
    let targets = body("async function barTargets() {");
    assert!(targets.contains("if (to > from) return rangeTargets(t.id, model, from, to);"));

    // What a typed-in pending piece is owed is paid as ops on exactly
    // its characters, after the text itself is in, in the same turn.
    let settle = body("async function settleTyping(t) {");
    let commit = settle
        .find("await commitTyping(t, value);")
        .expect("the text first");
    let pay = settle
        .find("await applyPend(t, piece);")
        .expect("then the formatting");
    assert!(commit < pay);
    assert!(settle.contains("const owed = pendRanges(t);"));
    // Whatever is about to rebuild the field from the engine's text
    // settles first, or a typed-in pending piece would lose its look.
    assert!(body("function flushSession(t) {").contains("await settleTyping(t);"));
    assert!(body("async function barTargets() {").contains("await settleTyping(t);"));
    let apply = body("async function applyPend(t, piece) {");
    assert!(apply.contains("rangeTargets(t.id, t.base, piece.from, piece.to)"));
    assert!(
        apply.contains("const ops = [...targets.pre];"),
        "the splits ride in front"
    );
    assert!(
        apply.contains("await sendTxn(ops,"),
        "quietly, like the typing it belongs to"
    );
    // An unused pending piece reaches nothing.
    assert!(PAGE
        .contains("if (shownLength(span) === 0 && !span.contains(sel.anchorNode)) span.remove();"));

    // Highlight is shown in the field...
    assert!(body("function typeBlocksFor(model) {")
        .contains(r##"if (r.highlight) piece.style.backgroundColor = "#" + r.highlight;"##));
    assert!(
        !PAGE.contains("letter spacing, highlight,"),
        "and no longer listed as a thing the preview lacks"
    );
}
