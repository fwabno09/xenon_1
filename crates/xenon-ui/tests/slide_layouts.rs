//! Slide layouts in the editor: the kinds of slide "New slide" offers, the
//! prompts in the boxes a new slide arrives with, and what one click on a
//! prompt does. Each test pins how the feature is built into the page.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use xenon_ui::PAGE;

/// The text of one function of the page's script, by its opening line.
fn body(start: &str) -> &'static str {
    xenon_ui::function_body(start).unwrap_or_else(|| panic!("{start} is in the page"))
}

/// The five kinds, in the engine's own words for them
/// (`add_slide{layout}`, op set 0.27).
const KINDS: [&str; 5] = [
    "title",
    "title_text",
    "two_columns",
    "picture_caption",
    "blank",
];

/// **"New slide" asks what kind.** Both buttons that add a slide -- under
/// the strip, and in the Slide dropdown -- open the same five choices,
/// and a choice is one `add_slide` naming the kind and the slide being
/// shown, whose design the new slide takes. The page builds none of the
/// slide itself: there is no box-drawing in this path at all.
#[test]
fn new_slide_offers_five_kinds_and_the_engine_makes_the_slide() {
    let pop = PAGE
        .split(r#"<div id="slidePop""#)
        .nth(1)
        .expect("the kinds");
    let pop = pop
        .split(r#"<div id="insertPop""#)
        .next()
        .expect("their end");
    let offered: Vec<&str> = pop
        .split(r#"data-layout=""#)
        .skip(1)
        .map(|rest| rest.split('"').next().expect("a kind"))
        .collect();
    assert_eq!(offered, KINDS, "the engine's five kinds, each offered once");
    for words in [
        ">Title<",
        ">Title and text<",
        ">Two columns<",
        ">Picture with caption<",
        ">Blank<",
    ] {
        assert!(pop.contains(words), "{words}");
    }

    for needed in [
        r#"$("stripAdd").addEventListener("click", () => openSlideKinds($("stripAdd")))"#,
        r#"$("addSlideBtn").addEventListener("click", () => openSlideKinds($("addSlideBtn")))"#,
        r#"kind.addEventListener("click", () => addSlide(kind.dataset.layout))"#,
    ] {
        assert!(PAGE.contains(needed), "{needed}");
    }
    let add = body("async function addSlide(layout) {");
    assert!(add.contains("const kind = { layout };"), "{add}");
    assert!(
        add.contains("kind.near = current;"),
        "the slide being shown is the one it matches: {add}"
    );
    assert!(add.contains("{ add_slide: kind }"), "{add}");
    assert!(
        !add.contains("add_shape") && !add.contains("add_title"),
        "the boxes are the layout's, not shapes the page adds: {add}"
    );
    assert!(
        !PAGE.contains("add_slide: {}"),
        "no way left to add a slide without saying what kind"
    );

    // Each kind is a picture of itself, and the picker closes like every
    // other pop-up: Esc, a press elsewhere, or its own button again.
    for kind in KINDS {
        assert!(
            PAGE.contains(&format!(r#"'[data-layout="{kind}"]': "lay"#)),
            "{kind} has an icon"
        );
    }
    assert!(body("function closePops() {").contains(r#""slidePop""#));
    assert!(body("function keySlideKinds(e) {").contains(r#"if (e.key === "Escape") closePops();"#));
    assert!(
        PAGE.contains("keySheets, keySlideKinds, keyEditor];"),
        "the kinds take their keys before the slide behind them does"
    );
    assert!(PAGE.contains(
        r##"if (!$("slidePop").hidden && !e.target.closest("#slidePop, #stripAdd, #addSlideBtn"))"##
    ));
}

/// **An empty box shows a prompt, and the prompt is not slide content.**
/// A box nothing has been put in is nothing in the engine's picture, so
/// the editor says what it is for: "Click to add title", in a dashed
/// outline, in the size, colour and place the engine says typed text will
/// have (`text_boxes`). It is drawn on the selection overlay -- chrome,
/// like the handles -- from the engine's answers alone, and nothing about
/// it is ever sent to the engine: it cannot reach a thumbnail, the slide
/// show or a saved file.
#[test]
fn an_empty_box_asks_to_be_filled_and_the_prompt_is_only_chrome() {
    for words in [
        "Click to add title",
        "Click to add subtitle",
        "Click to add text",
        "Click to add a picture",
    ] {
        assert!(PAGE.contains(words), "{words}");
    }
    // Which boxes: the slide's own placeholders with nothing in them.
    let kind = body("function promptKind(s) {");
    assert!(kind.contains("const ph = s.info.placeholder;"), "{kind}");
    assert!(
        kind.contains("if (!ph || s.info.has_text) return null;"),
        "{kind}"
    );
    assert!(
        kind.contains("s.info.hidden"),
        "a hidden box asks for nothing: {kind}"
    );

    // What it looks like comes from the engine's answer about the box.
    let load = body("async function loadShapes() {");
    assert!(
        load.contains("const boxes = answer.text_boxes || {};"),
        "{load}"
    );
    let node = body("function promptNode(s, kind, key) {");
    for needed in [
        "const look = box.typed || {};",
        "look.sz_centipt",
        "ECMA_ALIGN[look.align]",
        "previewFace(look.typeface)",
        "box.anchor",
    ] {
        assert!(node.contains(needed), "{needed}: {node}");
    }
    assert!(body("function paintPrompts() {")
        .contains("promptInk(s, s.box && s.box.typed ? s.box.typed.color : null)"));
    // The size is the text's own, at whatever size the slide is shown.
    assert!(node.contains("calc(var(--pt, 1px) * "), "{node}");
    assert!(body("function noteSlideScale() {").contains("w * 12700 / slideCx"));
    assert!(PAGE.contains(r#"new ResizeObserver(noteSlideScale).observe($("overlay"))"#));

    // Chrome: on the overlay, repainted with it, deaf to the pointer, and
    // gone while the box is typed in.
    let paint = body("function paintPrompts() {");
    assert!(
        paint.contains(r#"ov.querySelectorAll(":scope > .hit")"#),
        "{paint}"
    );
    assert!(
        paint.contains("typing && typing.id === d.dataset.id ? null : promptKind(s)"),
        "{paint}"
    );
    assert!(body("function paintOverlay() {").contains("paintPrompts();"));
    let rule = PAGE
        .split("  .phSay {\n")
        .nth(1)
        .expect("the prompt's rule");
    let rule = rule.split('}').next().expect("a closed rule");
    assert!(rule.contains("pointer-events: none;"), "{rule}");
    for function in [
        "function promptNode(s, kind, key) {",
        "function paintPrompts() {",
    ] {
        let text = body(function);
        for sends in ["fetch(", "postEdit(", "sendTxn("] {
            assert!(
                !text.contains(sends),
                "{function} tells the engine nothing ({sends})"
            );
        }
    }
    // The slide show and the strip show the engine's pictures and never
    // the overlay: the prompt's class is used nowhere else.
    let present = PAGE
        .split(r#"<div id="present""#)
        .nth(1)
        .expect("the slide show");
    let present = present.split("</div>\n\n").next().expect("its end");
    assert!(
        !present.contains("overlay") && !present.contains("phSay"),
        "{present}"
    );
}

/// **One click on a prompt does what it says.** A text box is typed in at
/// the first click -- not the second, as for a shape that has text -- and
/// the field starts in the box's own look, so the first letter is the
/// size and colour the engine is going to draw it in, and sits where the
/// engine will put it (top, middle or bottom of the box).
#[test]
fn one_click_types_in_an_empty_box_in_the_look_its_text_will_have() {
    let end = body("async function dragEnd() {");
    assert!(
        end.contains("if (answerPrompt(s, d.x0, d.y0)) return;"),
        "{end}"
    );
    let answer = body("function answerPrompt(s, clientX, clientY) {");
    assert!(
        answer.contains(r#"if (kind !== "picture") startTyping(s.id, { say: true });"#),
        "{answer}"
    );

    let lay = body("function layoutTypeBox() {");
    for needed in [
        r#"box.classList.toggle("middle", typing.anchor === "middle");"#,
        r#"box.classList.toggle("bottom", typing.anchor === "bottom");"#,
        "const run = own || emptyBoxRun(typing.id);",
        "box.style.fontFamily = !own && run.typeface ? previewFace(run.typeface) : \"\";",
    ] {
        assert!(lay.contains(needed), "{needed}: {lay}");
    }
    assert!(PAGE.contains("#typeBox.bottom { justify-content: flex-end; }"));
    let empty = body("function emptyBoxRun(id) {");
    assert!(
        empty.contains("const look = s && s.box ? s.box.typed : null;"),
        "{empty}"
    );
    // The bar shows that look too, and a size step starts from it.
    assert!(body("function caretLook(t) {").contains("|| emptyBoxRun(t.id);"));
    assert!(body("function syncBar() {").contains("|| emptyBoxRun(selectedId);"));
    // Where the text sits is the engine's word, which knows what a box
    // inherits from its layout.
    let anchor = body("function textAnchorOf(id) {");
    assert!(
        anchor.contains(r#"{ t: "top", ctr: "middle", b: "bottom" }[s.box.anchor]"#),
        "{anchor}"
    );
    assert!(body("async function startTyping(id, opts) {").contains("anchor: textAnchorOf(id),"));
    // The prompt goes while the box is typed in, and comes back if it is
    // left empty.
    assert!(body("async function startTyping(id, opts) {").contains("paintPrompts();"));
    assert!(body("async function stopTyping() {").contains("paintPrompts();"));
    assert!(body("function dropTyping() {").contains("paintPrompts();"));
}

/// **A picture box is filled by its picture.** Its button (or a picture
/// file dropped on it) puts the picture where the box is, cut to fill it
/// -- the same share from both sides, a crop that double-clicking has
/// back -- and takes the box away, as one step to undo. The picture is
/// added before the box is deleted, so it can never be given the box's
/// id. Elsewhere in the box a click only selects it; it is never typed in.
#[test]
fn a_picture_chosen_for_an_empty_picture_box_fills_it() {
    let answer = body("function answerPrompt(s, clientX, clientY) {");
    assert!(
        answer
            .contains("else if (onPictureButton(s.id, clientX, clientY)) choosePictureFor(s.id);"),
        "{answer}"
    );
    assert!(body("function choosePictureFor(id) {").contains("pictureBoxWaiting = id;"));
    assert!(PAGE.contains("if (file) insertImageFile(file, null, into);"));
    assert!(PAGE.contains("insertImageFile(file, slideFraction(e), pictureBoxAt(e));"));
    assert!(PAGE.contains(r#"else if (promptKind(now) === "picture") choosePictureFor(id);"#));
    assert!(body("function keyEnterOnShape(s) {")
        .contains(r#"else if (promptKind(s) === "picture") choosePictureFor(selectedId);"#));

    let fill = body("async function fillPictureBox(add, boxId, crop) {");
    assert!(
        fill.contains("const ops = [add, { delete_shape: { target: boxId } }];"),
        "added first, then the box deleted: {fill}"
    );
    assert!(fill.contains("return asOneStep(async () => {"), "{fill}");
    assert!(
        fill.contains("set_picture_crop: { target: created, ...crop }"),
        "{fill}"
    );
    // Filling is a crop, never a stretch: the frame is the box, and the
    // same share comes off both sides.
    let place = body("function boxPlace(pic, b) {");
    assert!(
        place.contains("const w = b.ext.cx, h = b.ext.cy;"),
        "{place}"
    );
    assert!(
        place.contains("const wide = (pic.width / pic.height) / (w / h);"),
        "{place}"
    );
    let stored = body("function storedCrop(crop, quarter) {");
    assert!(
        stored.contains("return { l: side, r: side, t: end, b: end };"),
        "{stored}"
    );
    // The box is looked for when the picture is ready, and must still be
    // an empty picture box then.
    assert!(body("async function insertImageFile(file, at, into) {")
        .contains(r#"slideShapes.find((s) => s.id === into && promptKind(s) === "picture")"#));
}
