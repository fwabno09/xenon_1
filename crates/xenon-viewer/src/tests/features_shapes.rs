//! Shape, picture and slide features end to end: what the server does,
//! and how the page asks.

use super::*;

/// **A slide is dragged to its place in the strip.** Pressing on a
/// slide and moving picks it up; letting go moves it there with one
/// `reorder_slide`, which Ctrl+Z undoes. The strip's pictures move with
/// their slides instead of all being drawn again.
#[test]
fn a_slide_is_dragged_to_its_place_in_the_strip() {
    let _guard = lock_globals();
    let port = start_test_server();
    open_deck(&corpus("three-slides.pptx").to_string_lossy()).expect("open");
    // Each slide, by its id.
    let title = |n: usize| {
        let q = format!(r#"{{"kind":"slide","index":{n}}}"#);
        let body = http_call(
            port,
            "GET",
            &format!("/api/model?q={}", percent_encode_for_test(&q)),
        )
        .1;
        let v = String::from_utf8_lossy(&body).into_owned();
        v.split(r#""object_id":"#)
            .nth(1)
            .and_then(|s| s.split(',').next())
            .unwrap_or("")
            .to_owned()
    };
    let before: Vec<String> = (0..3).map(title).collect();
    assert!(!before[0].is_empty(), "{:?}", before);
    assert!(
        before[0] != before[1] && before[1] != before[2] && before[0] != before[2],
        "three different slides"
    );
    // What the page sends on a drop of slide 1 after slide 3.
    let (code, body) = http_post(
        port,
        "/api/edit",
        r#"{"ops":[{"reorder_slide":{"slide":0,"to":2}}]}"#,
    );
    assert_eq!(code, 200, "{}", String::from_utf8_lossy(&body));
    let after: Vec<String> = (0..3).map(title).collect();
    assert_eq!(
        after,
        vec![before[1].clone(), before[2].clone(), before[0].clone()]
    );
    assert_eq!(
        http_post(port, "/api/edit", r#"{"ops":[{"undo":{}}]}"#).0,
        200
    );
    assert_eq!(
        (0..3).map(title).collect::<Vec<_>>(),
        before,
        "undo puts it back"
    );

    // The page: a press that moves picks the slide up; the drop is
    // where the line was; a reorder moves the pictures.
    for needle in [
        r#"<div id="stripDrop" hidden></div>"#,
        r#"$("strip").addEventListener("pointerdown", (e) => {"#,
        "if (Math.hypot(d.x - d.x0, d.y - d.y0) < STRIP_DRAG_START_PX) return;",
        "const to = stripTargetFor(stripGapAt(d.y), d.from);",
        "return gap > from ? gap - 1 : gap;",
        "permuteThumbs(moved.from, moved.to);",
        r#"const done = await postEdit({ ops: [{ reorder_slide: { slide: from, to } }] }, "reorder_slide", null,"#,
        "{ land: () => to });",
        "<td>Drag a slide</td>",
    ] {
        assert!(UI_HTML.contains(needle), "missing: {needle}");
    }
    assert!(
        !UI_HTML.contains(r#"draggable="true""#),
        "pointer events, not the browser's drag and drop"
    );
}

/// **A picture from this computer goes on the slide.** Insert > Image
/// opens the file chooser and a picture file dropped on the editor is
/// placed where it lands (in the empty picture box it lands on, where
/// there is one); either way the page sends one `add_picture` at the
/// picture's own size (made to fit), and the engine takes it through
/// the server and reports the new picture.
#[test]
fn a_picture_from_this_computer_goes_on_the_slide() {
    assert!(UI_HTML
        .contains(r#"<button id="insImage" type="button" title="A picture from this computer">"#));
    assert!(UI_HTML.contains(r#"<input id="imgFile" type="file" hidden accept="image/*">"#));
    assert!(
        UI_HTML.contains("insertImageFile(file, slideFraction(e), pictureBoxAt(e));"),
        "a drop lands where it is let go"
    );
    assert!(
        UI_HTML.contains("let w = pic.width * 9525;"),
        "its own size, 96 to the inch"
    );
    assert!(
        UI_HTML.contains("const k = Math.min(1, (slideCx * 0.8) / w, (slideCy * 0.8) / h);"),
        "made to fit"
    );
    assert!(UI_HTML.contains(r#"const KEPT_IMAGE_TYPES = { "image/png": "png", "image/jpeg": "jpeg", "image/gif": "gif" };"#));
    assert!(
        UI_HTML.contains("if (v.getUint16(entry, little) === 0x0112) {"),
        "a sideways phone photo is found"
    );
    assert!(
        UI_HTML.contains(
            "rot_60kdeg: Math.round(wholeTurn(place.deg + turn.rot) * 60000), flip_h: !!turn.flipH, flip_v: !!turn.flipV,"
        ),
        "and turned upright by its frame"
    );
    assert!(
        UI_HTML.contains("Xenon can add PNG, JPEG and GIF pictures"),
        "other kinds are turned away, saying why"
    );

    let _guard = lock_globals();
    let port = start_test_server();
    open_deck(&corpus("one-title.pptx").to_string_lossy()).expect("the smoke fixture must open");
    // A 1 x 1 PNG.
    let png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8DwHwAFBQIAX8jx0gAAAABJRU5ErkJggg==";
    let (code, result) = http_post(
        port,
        "/api/edit",
        &format!(
            r#"{{"ops":[{{"add_picture":{{"slide":0,"off_emu":{{"x":100,"y":100}},"ext_emu":{{"cx":952500,"cy":952500}},"format":"png","image_base64":"{png}"}}}}]}}"#
        ),
    );
    let result = String::from_utf8_lossy(&result).into_owned();
    assert_eq!(code, 200, "{result}");
    assert!(
        result.contains(r#""op":"add_picture""#) && result.contains(r#""created":""#),
        "{result}"
    );
    let id = result
        .split(r#""created":""#)
        .nth(1)
        .and_then(|r| r.split('"').next())
        .expect("the id");
    let q = format!(r#"{{"kind":"shape","object_id":"{id}"}}"#);
    let (code, view) = http_call(
        port,
        "GET",
        &format!("/api/model?q={}", percent_encode_for_test(&q)),
    );
    let view = String::from_utf8_lossy(&view).into_owned();
    assert_eq!(code, 200, "{view}");
    assert!(
        view.contains(r#""crop":{"l":0,"t":0,"r":0,"b":0}"#),
        "a picture: {view}"
    );
}

/// **Undo and redo.** The engine keeps the versions; the server says
/// whether there is a step either way, and that the deck is no longer
/// edited once every step is undone; the page offers the two buttons,
/// the Edit menu entries and Ctrl+Z / Ctrl+Y / Ctrl+Shift+Z, and sends
/// a burst of typing (or one action made of several transactions) as
/// one step.
#[test]
fn undo_and_redo_step_through_the_changes() {
    let _guard = lock_globals();
    let port = start_test_server();
    open_deck(&corpus("one-title.pptx").to_string_lossy()).expect("the smoke fixture must open");
    let state = || String::from_utf8_lossy(&http_call(port, "GET", "/api/deck").1).into_owned();
    assert!(
        state().contains(r#""can_undo":false,"can_redo":false"#),
        "{}",
        state()
    );

    let add = r#"{"ops":[{"add_slide":{}}],"undo_group":"g1"}"#;
    for _ in 0..2 {
        let (code, result) = http_post(port, "/api/edit", add);
        assert_eq!(code, 200, "{}", String::from_utf8_lossy(&result));
    }
    assert!(state().contains(r#""slide_count":3"#), "{}", state());
    assert!(state().contains(r#""edited":true"#));
    assert!(
        state().contains(r#""can_undo":true,"can_redo":false"#),
        "{}",
        state()
    );

    let (code, result) = http_post(port, "/api/edit", r#"{"ops":[{"undo":{}}]}"#);
    assert_eq!(code, 200, "{}", String::from_utf8_lossy(&result));
    // One group, one step: both slides went.
    assert!(state().contains(r#""slide_count":1"#), "{}", state());
    assert!(
        state().contains(r#""edited":false"#),
        "every step undone: {}",
        state()
    );
    assert!(
        state().contains(r#""can_undo":false,"can_redo":true"#),
        "{}",
        state()
    );
    let (code, _) = http_post(port, "/api/edit", r#"{"ops":[{"undo":{}}]}"#);
    assert_eq!(code, 400, "nothing left to undo");

    let (code, _) = http_post(port, "/api/edit", r#"{"ops":[{"redo":{}}]}"#);
    assert_eq!(code, 200);
    assert!(state().contains(r#""slide_count":3"#), "{}", state());
    assert!(state().contains(r#""edited":true"#));

    // The page: two buttons on the bar, the Edit menu, the keys.
    assert!(UI_HTML.contains(r#"<button id="fbUndo" class="fb" type="button" disabled title="Undo (Ctrl+Z)">Undo</button>"#));
    assert!(UI_HTML.contains(r#"<button id="fbRedo" class="fb" type="button" disabled title="Redo (Ctrl+Y)">Redo</button>"#));
    assert!(UI_HTML.contains(
        r#"{ label: "Undo", ic: "undo", hint: "Ctrl+Z", run: () => stepHistory(true) },"#
    ));
    assert!(UI_HTML.contains(r#"if (key === "z" || key === "y") {"#));
    assert!(UI_HTML.contains(r#"stepHistory(key === "z" && !e.shiftKey);"#));
    assert!(UI_HTML.contains(r#"data-i="redo""#), "redo has an icon");
    // What makes one step of several transactions.
    assert!(UI_HTML.contains(r#"return g ? { ...txn, undo_group: g } : txn;"#));
    assert!(UI_HTML.contains(r#"group: (opts && opts.group) || stepGroup || newGroup("typing"),"#));
    assert!(UI_HTML.contains(r#"if (!(await sendTxn(ops, "set_run_text", t.group))) return;"#));
    for action in [
        "drawEndNow(e)",
        "buildShapesNow(specs, label, asOne)",
        "duplicateIdsNow(ids, steps)",
        "asOneStep(pasteClipNow)",
    ] {
        assert!(UI_HTML.contains(action), "{action} runs as one step");
    }
    // A shape goes at the first press of Delete.
    assert!(!UI_HTML.contains("Click again to delete"));
}

/// **Double-click a picture and pull its sides in to crop it.** The
/// page's half: a double-click, Enter and the Crop button all lead to
/// the crop view; what it writes is the frame and the crop in ONE
/// transaction; Esc puts it back. The engine's half: the op the page
/// sends is accepted for a real picture, and the whole image is asked
/// for at the route the page uses.
#[test]
fn a_picture_is_cropped_by_pulling_its_sides_in() {
    assert!(
        UI_HTML.contains(r#"if (now && now.kind === "pic") startCrop(id);"#),
        "double-click"
    );
    assert!(
        UI_HTML.contains("startCrop(selectedId);"),
        "Enter and the Crop button"
    );
    assert!(UI_HTML.contains(
        r#"const ops = [reshapeOp(box), { set_picture_crop: { target: it.id, ...crop } }];"#
    ));
    assert!(
        UI_HTML.contains("else finishCrop(false);"),
        "Esc puts it back"
    );
    assert!(UI_HTML.contains("/api/picture/whole?id="));
    // The crop view is editor chrome: it sits in the overlay, never in
    // the slide's own picture.
    assert!(UI_HTML.contains("boxes.push(frameLayer(), cropLayer());"));
    // Only a picture on the slide itself, not a piece of a group.
    assert!(UI_HTML.contains(r#"if (!s || s.kind !== "pic" || s.depth !== 0) return;"#));

    let deck = include_bytes!("../../../../corpus/00_smoke/anim-media.pptx");
    let blobs = [Blob {
        name: "document",
        bytes: deck,
    }];
    let mut engine = Engine::open(&blobs, "{}").expect("the deck opens");
    let slide = engine
        .model_view(r#"{"kind":"slide","index":0}"#)
        .expect("the slide view");
    let id = slide
        .split(r#""shapes":[{"object_id":""#)
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .expect("the picture")
        .to_string();
    let view = engine
        .model_view(&format!(r#"{{"kind":"shape","object_id":"{id}"}}"#))
        .expect("the shape view");
    assert!(
        view.contains(r#""crop":{"l":0,"t":0,"r":0,"b":0}"#),
        "{view}"
    );
    engine
        .apply_transaction(&format!(
            r#"{{"ops":[{{"set_shape_transform":{{"target":"{id}","off_emu":{{"x":700000,"y":500000}},"ext_emu":{{"cx":1800000,"cy":1500000}},"rot_60kdeg":0,"flip_h":false,"flip_v":false}}}},{{"set_picture_crop":{{"target":"{id}","l":10000,"t":0,"r":0,"b":0}}}}]}}"#
        ))
        .expect("cropped");
    let view = engine
        .model_view(&format!(r#"{{"kind":"shape","object_id":"{id}"}}"#))
        .expect("the shape view");
    assert!(
        view.contains(r#""crop":{"l":10000,"t":0,"r":0,"b":0}"#),
        "{view}"
    );
    // This deck's picture is a video's poster frame with no image the
    // engine can decode: the route says so rather than inventing one.
    assert_eq!(
        engine.picture_source_png(&id, 1600).expect("a picture"),
        None
    );
}

/// **Every corner and side resizes, and a circle turns, holding at 0,
/// 45, 90...** A picture has those in place of the Arrange button,
/// whose other choices are still under Shape.
#[test]
fn a_picture_has_eight_handles_and_a_circle_to_turn_it() {
    assert!(UI_HTML.contains(
        "const HANDLE_AT = [[-1, -1], [0, -1], [1, -1], [1, 0], [1, 1], [0, 1], [-1, 1], [-1, 0]];"
    ));
    assert!(UI_HTML.contains("const SNAP_EVERY = 45, SNAP_WITHIN = 6;"));
    let part = |start: &str| {
        let rest = UI_HTML.split(start).nth(1).expect("the function");
        rest.split("\n}\n").next().expect("its body")
    };
    assert!(part("function turnedBox(it, d) {").contains("deg = wholeTurn(held)"));
    assert!(part("function syncBar() {").contains(
        r#"$("fbArrange").hidden = picked.size === 1 && !!picked1 && picked1.kind === "pic";"#
    ));
    for kept in ["zFront", "zBack", "flipH", "flipV"] {
        assert!(
            UI_HTML.contains(&format!(r#"<button id="{kept}""#)),
            "{kept} is still under Shape"
        );
    }
    // The slide keeps its size when a handle reaches past its edge: fitted
    // to its room, the room clips (it scrolls only when the slide is shown
    // larger than fits, and then the slide's size is not the room's).
    let stage = UI_HTML
        .split("  #stageView {")
        .nth(1)
        .expect("the slide's room");
    assert!(stage
        .split('}')
        .next()
        .expect("its rule")
        .contains("overflow: clip;"));

    // What a handle writes: box, angle and mirroring in the one op.
    let deck = include_bytes!("../../../../corpus/00_smoke/anim-media.pptx");
    let blobs = [Blob {
        name: "document",
        bytes: deck,
    }];
    let mut engine = Engine::open(&blobs, "{}").expect("the deck opens");
    let slide = engine
        .model_view(r#"{"kind":"slide","index":0}"#)
        .expect("the slide view");
    let id = slide
        .split(r#""shapes":[{"object_id":""#)
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .expect("the picture")
        .to_string();
    engine
        .apply_transaction(&format!(
            r#"{{"ops":[{{"set_shape_transform":{{"target":"{id}","off_emu":{{"x":250000,"y":350000}},"ext_emu":{{"cx":2000000,"cy":1500000}},"rot_60kdeg":2700000,"flip_h":false,"flip_v":false}}}}]}}"#
        ))
        .expect("the picture turns");
    let view = engine
        .model_view(&format!(r#"{{"kind":"shape","object_id":"{id}"}}"#))
        .expect("the shape view");
    assert!(view.contains(r#""rot_60kdeg":2700000"#), "{view}");

    // That it shows, on something that can be seen (that picture is blank).
    let blobs = [Blob {
        name: "document",
        bytes: BLANK_DECK,
    }];
    let mut engine = Engine::open(&blobs, "{}").expect("the blank template opens");
    let made = engine
        .apply_transaction(
            r#"{"ops":[{"add_shape":{"slide":0,"kind":"rectangle","off_emu":{"x":1000000,"y":1000000},"ext_emu":{"cx":4000000,"cy":1500000},"text":""}}]}"#,
        )
        .expect("a rectangle");
    let id = made
        .split(r#""created":""#)
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .expect("its id")
        .to_string();
    engine
        .apply_transaction(&format!(
            r#"{{"ops":[{{"set_shape_fill":{{"target":"{id}","fill":{{"solid":"C00000"}}}}}}]}}"#
        ))
        .expect("a fill to see it by");
    let square = engine.render_png(0, r#"{"scale":0.25}"#).expect("a render");
    engine
        .apply_transaction(&format!(
            r#"{{"ops":[{{"set_shape_transform":{{"target":"{id}","rot_60kdeg":2700000}}}}]}}"#
        ))
        .expect("it turns");
    assert!(
        engine.render_png(0, r#"{"scale":0.25}"#).expect("a render") != square,
        "and it shows"
    );
}

/// **A picture can be selected, moved and resized.** Reported: "when I
/// open a Google Slides [deck] I can't adjust/edit the images, they are
/// stuck in place". Nothing about that deck was unusual -- its images
/// are ordinary `p:pic` elements -- but the engine's shape view did not
/// answer for a picture, so the page had no box to draw a selection on,
/// and `set_shape_transform` did not accept one, so there was nothing
/// to send had it been selected. Both are fixed in the engine; here the
/// page's own part is held, and the round trip is run on a deck with
/// pictures the way the page runs it: ask the slide what is on it, ask
/// for a picture's box, move it, ask again.
#[test]
fn a_picture_can_be_selected_moved_and_resized() {
    // The page asks the shape view about every object on the slide and
    // draws a box for whatever answers with one -- no kind is left out.
    let load = UI_HTML
        .split("async function loadShapes() {")
        .nth(1)
        .expect("loadShapes");
    assert!(
        load.contains(r#"await fetch("/api/shapes?n=" + slide)"#),
        "one answer for the whole slide, every kind of shape in it"
    );
    assert!(UI_HTML.contains("flat = (answer.shapes || []).map((row) => shapeRowOf(row, boxes));"));
    let paint = UI_HTML
        .split("function paintOverlay() {")
        .nth(1)
        .expect("paintOverlay");
    let paint = paint.split("\n}\n").next().expect("its body");
    assert!(paint.contains("if (!x || !x.off || !x.ext || slideCx <= 0 || slideCy <= 0) continue;"));
    assert!(
        !paint.contains(r#"kind === "sp""#) && !paint.contains("kind !=="),
        "a box for every kind that has one"
    );

    // A picture resizes in proportion by a corner, and the drag and the
    // op get their box from the one function.
    let ext = UI_HTML
        .split("function reshapedBox(it, d) {")
        .nth(1)
        .expect("reshapedBox");
    let ext = ext.split("\n}\n").next().expect("its body");
    assert!(ext.contains(
        r#"if (d.hx && d.hy && w0 > 0 && h0 > 0 && (it.kind === "pic") !== !!d.shift) {"#
    ));
    for user in [
        "function paintDrag() {",
        "async function dragEnd() {",
        "function paintFrame() {",
    ] {
        let body = UI_HTML.split(user).nth(1).expect("a user of it");
        assert!(
            body.split("\n}\n")
                .next()
                .expect("its body")
                .contains("draggedBox("),
            "{user}"
        );
    }

    // The engine's side, on a real deck with two pictures.
    let deck = include_bytes!("../../../../corpus/00_smoke/anim-media.pptx");
    let blobs = [Blob {
        name: "document",
        bytes: deck,
    }];
    let mut engine = Engine::open(&blobs, "{}").expect("the deck opens");
    let slide = engine
        .model_view(r#"{"kind":"slide","index":0}"#)
        .expect("the slide view");
    let id = slide
        .split(r#""shapes":[{"object_id":""#)
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .expect("the first object on the slide")
        .to_string();
    assert!(
        slide.contains(&format!(r#"{{"object_id":"{id}","node_kind":"pic"}}"#)),
        "{slide}"
    );
    let shape = |engine: &mut Engine| {
        engine
            .model_view(&format!(r#"{{"kind":"shape","object_id":"{id}"}}"#))
            .expect("the shape view answers for a picture")
    };
    assert!(
        shape(&mut engine).contains(r#""xfrm":{"off":{"x":"#),
        "a box to select"
    );
    engine
        .apply_transaction(&format!(
            r#"{{"ops":[{{"set_shape_transform":{{"target":"{id}","off_emu":{{"x":250000,"y":350000}},"ext_emu":{{"cx":2000000,"cy":1500000}}}}}}]}}"#
        ))
        .expect("the picture moves and resizes");
    let moved = shape(&mut engine);
    assert!(
        moved.contains(r#""off":{"x":250000,"y":350000}"#),
        "{moved}"
    );
    assert!(
        moved.contains(r#""ext":{"cx":2000000,"cy":1500000}"#),
        "{moved}"
    );
}

/// **Tables and charts move as one, like pictures.** Asked for in
/// those words. Two kinds were stuck: a table or chart inside an opened
/// deck (a graphic frame the shape view would not describe and
/// `set_shape_transform` would not move), and one made from the Insert
/// menu (forty separate shapes, moved a cell at a time). Now the engine
/// describes and moves frames and groups, the page draws one box per
/// top-level object, and Insert builds a chart or diagram as one group.
/// A piece of a group is typed in by double-clicking it. (A table from
/// Insert is the file's own kind of table since op set 0.28: one frame,
/// made by one `add_table`.)
#[test]
fn tables_and_charts_move_as_one() {
    // One box per top-level object.
    assert!(body("function paintOverlay() {").contains("if (s.depth !== 0) continue;"));
    // Insert builds one group, and selects it.
    let build = body("async function buildShapesNow(specs, label, asOne) {");
    assert!(build.contains("{ group_shapes: { targets: ids } }"));
    assert!(build.contains("await selectShape(group);"));
    for insert in [
        "async function insertChart(",
        "async function insertDiagram(",
    ] {
        let f = UI_HTML.split(insert).nth(1).expect("the insert function");
        let f = f.split("\n}\n").next().expect("its body");
        assert!(
            f.contains(r#""add_shape", true)"#),
            "{insert} builds one group"
        );
    }
    // A table is one frame from the start: one op, no shapes to group.
    let table = body("async function insertTable(rows, cols) {");
    assert!(table.contains(
        "{ add_table: { slide: current, rows, cols, off_emu: off, ext_emu: { cx, cy } } }"
    ));
    assert!(!table.contains("add_shape"), "{table}");
    // Typing reaches a piece of a group, placed where it really is.
    assert!(body("function memberAt(id, clientX, clientY) {").contains("membersOf(g).filter"));
    // (A picture's double-click crops it instead.)
    assert!(UI_HTML.contains("        else typeAt(id, e.clientX, e.clientY);"));
    assert!(body("function layoutTypeBox() {")
        .contains("const inGroup = !!s && s.depth > 0 && !!slideBox(s);"));
    // A table frame has no resize corner.
    assert!(body("function paintFrame() {")
        .contains(r#"(it.kind === "graphicFrame" && it.frame === "table")"#));

    // The engine's side, on a slide with a table frame and a group.
    let blobs = [Blob {
        name: "document",
        bytes: BLANK_DECK,
    }];
    let mut engine = Engine::open(&blobs, "{}").expect("the blank template opens");
    let made = engine
        .apply_transaction(
            r#"{"ops":[
                    {"add_shape":{"slide":0,"kind":"rectangle","off_emu":{"x":1000000,"y":1000000},"ext_emu":{"cx":1000000,"cy":500000},"text":"a"}},
                    {"add_shape":{"slide":0,"kind":"rectangle","off_emu":{"x":2000000,"y":1000000},"ext_emu":{"cx":1000000,"cy":500000},"text":"b"}}
                ]}"#,
        )
        .expect("two cells");
    let ids: Vec<String> = made
        .split(r#""created":""#)
        .skip(1)
        .filter_map(|rest| rest.split('"').next().map(str::to_string))
        .collect();
    let grouped = engine
        .apply_transaction(&format!(
            r#"{{"ops":[{{"group_shapes":{{"targets":["{}","{}"]}}}}]}}"#,
            ids[0], ids[1]
        ))
        .expect("grouped as the page groups them");
    let group = grouped
        .split(r#""created":""#)
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .expect("the group's id")
        .to_string();
    let view = |engine: &mut Engine, id: &str| {
        engine
            .model_view(&format!(r#"{{"kind":"shape","object_id":"{id}"}}"#))
            .expect("the shape view answers")
    };
    assert!(view(&mut engine, &group)
        .contains(r#""bounds":{"x":1000000,"y":1000000,"cx":2000000,"cy":500000}"#));
    engine
        .apply_transaction(&format!(
            r#"{{"ops":[{{"set_shape_transform":{{"target":"{group}","off_emu":{{"x":3000000,"y":2000000}}}}}}]}}"#
        ))
        .expect("the group moves");
    // A cell moved with it, and says where it is now.
    let cell = view(&mut engine, &ids[1]);
    assert!(
        cell.contains(r#""bounds":{"x":4000000,"y":2000000,"cx":1000000,"cy":500000}"#),
        "{cell}"
    );
}

/// **A Themes button with twelve to choose from, and a way back.**
#[test]
fn themes_are_offered_drawn_applied_and_taken_off() {
    let _guard = lock_globals();
    let port = start_test_server();
    open_deck(&corpus("one-title.pptx").to_string_lossy()).expect("the smoke fixture must open");
    let get = |path: &str| http_call(port, "GET", path);
    let text = |path: &str| String::from_utf8_lossy(&get(path).1).into_owned();

    assert_eq!(text("/api/themes").matches(r#""id":""#).count(), 12);
    for theme in &xenon_core::themes::DECK_THEMES {
        let (code, card) = get(&format!("/api/theme/preview?id={}", theme.id));
        assert_eq!(code, 200, "{}", theme.id);
        assert!(card.starts_with(b"\x89PNG"), "{}", theme.id);
    }
    assert_eq!(get("/api/theme/preview?id=none").0, 404);

    let plain = get("/api/slide?n=0&scale=1").1;
    assert!(text("/api/deck").contains(r#""theme":null,"original_look":false"#));
    let set = |id: &str| {
        http_post(
            port,
            "/api/edit",
            &format!(r#"{{"ops":[{{"set_theme":{{"id":"{id}"}}}}]}}"#),
        )
        .0
    };
    assert_eq!(set("espresso"), 200);
    assert!(text("/api/deck").contains(r#""theme":"espresso","original_look":true"#));
    assert!(
        get("/api/slide?n=0&scale=1").1 != plain,
        "the slide shows it"
    );
    assert_eq!(set("original"), 200);
    assert!(
        get("/api/slide?n=0&scale=1").1 == plain,
        "and shows the original again"
    );

    // One button on the bar, out of the way while text is being typed.
    assert_eq!(UI_HTML.matches(r#"id="fbThemes""#).count(), 1);
    assert!(UI_HTML.contains(r#"$("fbThemes").hidden = apart;"#));
}

/// **Insert offers what the engine can really make, and says what the
/// rest is.** Shapes are `add_shape` plus a preset the renderer draws;
/// a line is the engine's own `line` kind; a table, a chart and a
/// diagram are built from those same shapes -- and the page says so in
/// words where it offers them, because their names would otherwise
/// promise PowerPoint's own table, chart and SmartArt objects.
#[test]
fn insert_builds_only_from_shapes_the_engine_can_make() {
    for needed in [
        r#"id="fbInsert""#,
        r#"id="insertPop""#,
        r#"data-draw="line""#,
        r#"data-arrow="end""#,
        r#"id="tblGrid""#,
        r#"data-chart="column""#,
        r#"data-diagram="process""#,
        "async function buildShapes",
        "function chartSpecs",
        "function diagramSpecs",
        "async function insertTable",
    ] {
        assert!(UI_HTML.contains(needed), "Insert needs {needed}");
    }
    // Every outline the menu offers is one the renderer draws -- the
    // engine's own list, read from its refusal of a preset it lacks.
    let supported = engine_supported_geometries();
    let mut offered = 0;
    for piece in UI_HTML.split(r#"data-preset=""#).skip(1) {
        let preset = piece.split('"').next().expect("a closed attribute");
        assert!(
            supported.iter().any(|s| s == preset),
            "Insert offers the outline {preset:?}, which the renderer would draw as a plain box"
        );
        offered += 1;
    }
    assert!(
        offered >= 10,
        "the gallery should offer a real choice, found {offered}"
    );
    // The builders make nothing but shapes: no op is named in them that
    // writes a table, a chart or a diagram part.
    let build = UI_HTML
        .split("async function buildShapes")
        .nth(1)
        .expect("buildShapes");
    let build = build
        .split("\n/// A line from where the drag began")
        .next()
        .expect("its body");
    assert!(
        build.contains("add_shape"),
        "everything inserted is an add_shape"
    );
    for honest in [
        "not PowerPoint's own table, chart and SmartArt objects".to_lowercase(),
        "it is a drawing of your numbers, not a chart linked to a spreadsheet".to_string(),
    ] {
        assert!(
            UI_HTML.to_lowercase().contains(&honest),
            "the page must say what these are: {honest:?}"
        );
    }
}
