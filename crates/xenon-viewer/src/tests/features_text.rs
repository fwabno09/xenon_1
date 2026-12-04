//! Text features end to end: what the server does, and how the page asks.

use super::*;

/// **Spelling and grammar lines live in the editor and nowhere else.**
/// Asked for: red under a spelling mistake, blue under a grammar one,
/// a click for the fix -- and "all of the spell check lines should also
/// not be seen in present mode if the user does not want to make the
/// suggested fixes". The check reports boxes; it changes neither the
/// document, nor the picture of it that the slide show is made of.
#[test]
fn proofreading_reports_boxes_and_leaves_slide_show_and_document_alone() {
    let _guard = lock_globals();
    let port = start_test_server();
    open_deck(&corpus("one-title.pptx").to_string_lossy()).expect("the smoke fixture must open");
    let (code, made) = http_post(
        port,
        "/api/edit",
        r#"{"ops":[{"add_shape":{"slide":0,"kind":"textbox","off_emu":{"x":500000,"y":500000},"ext_emu":{"cx":6000000,"cy":900000},"text":"He don't like teh rings"}}]}"#,
    );
    assert_eq!(code, 200, "{}", String::from_utf8_lossy(&made));
    let get = |path: &str| http_call(port, "GET", path).1;
    let picture = get("/api/slide?n=0&scale=1");
    let saved = || http_post(port, "/api/save", "").1;
    let document = saved();

    let found = String::from_utf8_lossy(&get("/api/proof?n=0")).into_owned();
    assert!(
        found.contains(r#""kind":"grammar""#) && found.contains(r#""fixes":["doesn't"]"#),
        "{found}"
    );
    assert!(
        found.contains(r#""kind":"spelling","message":"Spelling","was":"teh""#),
        "{found}"
    );
    assert!(
        found.contains(r#""boxes":[{"x":"#),
        "placed on the slide: {found}"
    );
    let (code, fixes) = http_post(port, "/api/proof/suggest", "teh");
    assert_eq!(code, 200);
    assert!(String::from_utf8_lossy(&fixes).starts_with(r#"{"fixes":["the""#));

    assert_eq!(
        get("/api/slide?n=0&scale=1"),
        picture,
        "no line is in the slide's picture"
    );
    assert_eq!(saved(), document, "and none is in the document");

    // The page: presenting takes the layer and the typing marks away.
    let part = |start: &str| {
        let rest = UI_HTML.split(start).nth(1).expect("the function");
        rest.split("\n}\n").next().expect("its body").to_string()
    };
    let enter = part("async function enterPresent(withNotes) {");
    assert!(enter.contains("paintProof();") && enter.contains("clearTypedProof();"));
    let paint = part("function paintProof() {");
    assert!(paint.contains("layer.hidden = presenting;"));
    assert!(paint.contains(
        "if (presenting || slideCx <= 0 || slideCy <= 0) { layer.replaceChildren(); return; }"
    ));
    assert!(part("async function exitPresent() {").contains("paintProof();"));
    let show = UI_HTML
        .split(r#"<div id="present" hidden>"#)
        .nth(1)
        .expect("the slide show");
    let show = show.split("</section>").next().unwrap_or("");
    assert!(
        !show.contains(r#"id="proofLayer""#),
        "the layer is not inside the slide show"
    );
    // A fix goes through the text ops, so formatting is kept.
    assert!(part("async function fixOnSlide(issue, to) {").contains("lineOps(issue.id, para, was,"));
}

/// The typing field shows text in the face the engine's picture will show
/// it in, so the text does not change face when the typing ends. The four
/// families are the engine's own, by name -- held here against the engine.
#[test]
fn the_typing_field_names_the_engines_own_faces() {
    let dress = body("function dressText(el, props, unit, face, decorate) {");
    assert!(dress.contains("el.style.fontFamily = previewFace(face);"));
    for (typeface, family) in [
        ("Calibri", xenon_core::fonts::FontFamily::Carlito),
        ("Times New Roman", xenon_core::fonts::FontFamily::Tinos),
        ("Courier New", xenon_core::fonts::FontFamily::Cousine),
        ("Cambria", xenon_core::fonts::FontFamily::Caladea),
        // Not one of the page's own faces, and not one of the engine's.
        ("Georgia", xenon_core::fonts::FontFamily::Carlito),
    ] {
        assert_eq!(
            xenon_core::fonts::family_for_typeface(typeface),
            family,
            "{typeface}"
        );
        let own = UI_HTML.contains(&format!(r#"  "{}": '"#, typeface.to_lowercase()));
        assert_eq!(own, typeface != "Georgia", "{typeface} in OWN_FACES");
    }
}

/// The page reads a bullet and a font in the very words the ops take --
/// which is the engine's promise, kept here against the engine: a bullet
/// that is set is the bullet read back, and a font likewise.
#[test]
fn a_bullet_and_a_font_read_back_in_the_words_the_ops_take() {
    let blobs = [Blob {
        name: "document",
        bytes: BLANK_DECK,
    }];
    let mut engine = Engine::open(&blobs, "{}").expect("the blank template opens");
    let made = engine
        .apply_transaction(
            r#"{"ops":[{"add_shape":{"slide":0,"kind":"textbox","name":"T","off_emu":{"x":100,"y":100},"ext_emu":{"cx":3000000,"cy":900000},"text":"one"}}]}"#,
        )
        .expect("a text box");
    let id = made
        .split(r#""created":""#)
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .expect("the new shape's id")
        .to_string();
    for bullet in [
        r#"{"char":"-"}"#,
        r#"{"auto_num":"arabicPeriod"}"#,
        r#""none""#,
    ] {
        engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"set_paragraph_bullet":{{"target":"{id}:p0","bullet":{bullet}}}}}]}}"#
            ))
            .expect("a bullet");
        let text = engine
            .model_view(&format!(r#"{{"kind":"text","object_id":"{id}"}}"#))
            .expect("the text view");
        assert!(
            text.contains(&format!(r#""bullet":{bullet}"#)),
            "{bullet}: {text}"
        );
    }
    engine
        .apply_transaction(&format!(
            r#"{{"ops":[{{"set_run_font":{{"target":"{id}:p0:r0","typeface":"Georgia"}}}}]}}"#
        ))
        .expect("a font");
    let text = engine
        .model_view(&format!(r#"{{"kind":"text","object_id":"{id}"}}"#))
        .expect("the text view");
    assert!(text.contains(r#""typeface":"Georgia""#), "{text}");
}

/// The transaction a pending piece becomes is one the engine takes,
/// landing on those characters and no others: "two", typed after "one "
/// with bold and a highlight pending.
#[test]
fn a_pending_piece_becomes_a_transaction_on_exactly_its_characters() {
    let blobs = [Blob {
        name: "document",
        bytes: BLANK_DECK,
    }];
    let mut engine = Engine::open(&blobs, "{}").expect("the blank template opens");
    let made = engine
        .apply_transaction(
            r#"{"ops":[{"add_shape":{"slide":0,"kind":"textbox","name":"T","off_emu":{"x":100,"y":100},"ext_emu":{"cx":3000000,"cy":900000},"text":"one two"}}]}"#,
        )
        .expect("a text box");
    let id = made
        .split(r#""created":""#)
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .expect("the new shape's id")
        .to_string();
    engine
        .apply_transaction(&format!(
            r#"{{"ops":[
                    {{"split_run":{{"target":"{id}:p0:r0","at":4}}}},
                    {{"set_run_style":{{"target":"{id}:p0:r1","bold":true}}}},
                    {{"set_run_highlight":{{"target":"{id}:p0:r1","color_rgb":"FFE94A"}}}}
                ]}}"#
        ))
        .expect("the pending piece's transaction");
    let text = engine
        .model_view(&format!(r#"{{"kind":"text","object_id":"{id}"}}"#))
        .expect("the text view");
    let first = text
        .split(r#""text":"one ""#)
        .nth(1)
        .expect("the untouched half");
    let first = first
        .split(r#""text":"two""#)
        .next()
        .expect("up to the typed half");
    assert!(
        first.contains(r#""b":false"#) && first.contains(r#""highlight":null"#),
        "{text}"
    );
    let second = text
        .split(r#""text":"two""#)
        .nth(1)
        .expect("the typed half");
    assert!(
        second.contains(r#""b":true"#) && second.contains(r#""highlight":"FFE94A""#),
        "{text}"
    );
}

/// **A highlight can be taken off again.** Asked for directly: "in
/// highlighting add a none / no highlight button that removes the
/// highlighting". The highlighter's palette has the same "none" row
/// the fill and background palettes have, and it sends the op's own
/// way of saying none -- `color_rgb: null`, which the engine learned
/// for this (op set 0.22). Before that a highlight, once on, could
/// only be recoloured.
#[test]
fn the_highlighter_can_take_a_highlight_off() {
    let pick = UI_HTML
        .split("function pickHighlight(anchor) {")
        .nth(1)
        .expect("pickHighlight");
    let pick = pick.split("\n}\n").next().expect("its body");
    assert!(
        pick.contains(r#"none: "No highlight","#),
        "the palette offers it"
    );
    assert!(pick.contains(r#"barRuns("set_run_highlight", () => ({ color_rgb: hex }));"#));
    // "None" must not become the remembered colour of the highlighter.
    assert!(pick.contains("if (hex) lastHlHex = hex;"));
    // The palette's own none row hands its caller null.
    assert!(UI_HTML
        .contains(r#"$("palNone").addEventListener("click", () => choosePaletteColour(null));"#));

    // And null is something the engine takes, and acts on.
    let blobs = [Blob {
        name: "document",
        bytes: BLANK_DECK,
    }];
    let mut engine = Engine::open(&blobs, "{}").expect("the blank template opens");
    let made = engine
        .apply_transaction(
            r#"{"ops":[{"add_shape":{"slide":0,"kind":"textbox","name":"T","off_emu":{"x":100,"y":100},"ext_emu":{"cx":3000000,"cy":900000},"text":"lit"}}]}"#,
        )
        .expect("a text box");
    let id = made
        .split(r#""created":""#)
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .expect("the new shape's id")
        .to_string();
    let mut highlight = |value: &str| {
        engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"set_run_highlight":{{"target":"{id}:p0:r0","color_rgb":{value}}}}}]}}"#
            ))
            .expect("a highlight op");
        engine
            .model_view(&format!(r#"{{"kind":"text","object_id":"{id}"}}"#))
            .expect("the text view")
    };
    let on = highlight(r#""FFE94A""#);
    assert!(on.contains(r#""highlight":"FFE94A""#), "{on}");
    let off = highlight("null");
    assert!(off.contains(r#""highlight":null"#), "{off}");
}

/// **The box being typed in is the colour of what is behind it.**
/// Reported: "when typing with colored text the textbox turns black ...
/// keep the textbox white while typing unless of course the textbox's
/// color is changed by the user", and then: "match text box colors to
/// background colors". The veil used to be guessed from the TEXT's
/// colour (light text, so a dark veil), which is how yellow text on a
/// white slide got a black box. It is now what the slide shows there:
/// the shape's own fill, else the shape under it, else the slide's
/// background as the engine reports it -- white where none is set.
/// The text's colour decides nothing unless a picture is behind it.
#[test]
fn the_typing_box_is_the_colour_of_what_is_behind_it() {
    let behind = body("function colourBehind(s) {");
    let own = behind
        .find("if (own) return own;")
        .expect("the shape's own fill first");
    let under = behind
        .find("const hex = solid(under);")
        .expect("then the shape under it");
    let slide = behind
        .find("slideFlags[current].background")
        .expect("then the slide's background");
    assert!(own < under && under < slide, "in that order");
    assert!(
        behind.contains(r#"if (!back) return "FFFFFF";"#),
        "white when nothing says otherwise"
    );
    assert!(
        !behind.contains("hexLuma") && !behind.contains("ink"),
        "the text's colour is not consulted"
    );

    let layout = body("function layoutTypeBox() {");
    assert!(layout.contains("const behind = colourBehind(s);"));
    // The one place the text's colour picks light or dark: nothing is known.
    let known = layout
        .split("} else {")
        .next()
        .expect("the known-colour branch");
    assert!(
        !known.contains("rgba(22, 20, 30"),
        "a known colour is never swapped for a dark veil"
    );
    assert!(
        UI_HTML.contains("background: v.background || null,"),
        "read from the slide view"
    );

    // The engine's side of it: the slide view reports the background and
    // follows the op that sets it.
    let blobs = [Blob {
        name: "document",
        bytes: BLANK_DECK,
    }];
    let mut engine = Engine::open(&blobs, "{}").expect("the blank template opens");
    let view = |engine: &mut Engine| {
        engine
            .model_view(r#"{"kind":"slide","index":0}"#)
            .expect("the slide view")
    };
    let blank = view(&mut engine);
    assert!(
        blank.contains(r#""background":{"kind":"solid","srgb":"FFFFFF"}"#),
        "{blank}"
    );
    engine
        .apply_transaction(
            r#"{"ops":[{"set_slide_background":{"slide":0,"fill":{"solid":"0F172A"}}}]}"#,
        )
        .expect("a dark slide");
    let dark = view(&mut engine);
    assert!(
        dark.contains(r#""background":{"kind":"solid","srgb":"0F172A"}"#),
        "{dark}"
    );
}

/// Left, centre, right and justify: ONE Align button in the bar and one
/// at the text, each opening the same dropdown of four -- never four
/// buttons in a row. Each value is one the engine's
/// `set_paragraph_align` accepts. With a caret and no selection the
/// paragraph aligned is the caret's, not the whole box.
#[test]
fn alignment_is_one_button_with_four_choices_in_the_bar_and_at_the_text() {
    assert_eq!(
        UI_HTML
            .matches(r#"<button id="fbAlign" class="fb alignBtn""#)
            .count(),
        1
    );
    assert!(UI_HTML
        .contains(r#"$("fbAlign").addEventListener("click", () => openAlignMenu($("fbAlign")));"#));
    assert!(UI_HTML.contains(
        r#"const ALIGN_CHOICES = [["left", "Left"], ["center", "Centre"], ["right", "Right"], ["justify", "Justify"]];"#
    ));
    let menu = UI_HTML
        .split("function openAlignMenu(anchor) {")
        .nth(1)
        .expect("openAlignMenu");
    let menu = menu.split("\n}\n").next().expect("its body");
    assert!(menu.contains(r#"barParas("set_paragraph_align", { align: value })"#));
    // The separate buttons are gone, from both places.
    for old in [
        "fbAlL", "fbAlC", "fbAlR", "fbAlJ", "mtAlL", "mtAlC", "mtAlR", "mtAlJ",
    ] {
        assert!(
            !UI_HTML.contains(&format!(r#"id="{old}""#)),
            "{old} should be in the dropdown now"
        );
    }
    // The four values are the engine's own.
    let blobs = [Blob {
        name: "document",
        bytes: BLANK_DECK,
    }];
    let mut engine = Engine::open(&blobs, "{}").expect("the blank template opens");
    let mut refusal = |value: &str| {
        engine
            .apply_transaction(&format!(
                r#"{{"ops":[{{"set_paragraph_align":{{"target":"00000000000000000000000000000000:p0","align":"{value}"}}}}]}}"#
            ))
            .expect_err("no such shape")
            .record()
            .to_string()
    };
    for value in ["left", "center", "right", "justify"] {
        // Refused for the missing shape, never for the alignment word.
        let record = refusal(value);
        assert!(record.contains("resolves to no shape"), "{value}: {record}");
    }
    // ...which a word the engine does NOT know is: the check above can fail.
    let record = refusal("sideways");
    assert!(!record.contains("resolves to no shape"), "{record}");
    let targets = UI_HTML
        .split("async function barTargets() {")
        .nth(1)
        .expect("barTargets");
    let targets = targets.split("\n}\n").next().expect("its body");
    assert!(
        targets.contains("textRange(model, from, from).paras"),
        "a caret aligns its own paragraph"
    );
}

/// **While text is being typed, the bar is the text's alone -- and has
/// everything that can be done to text.** In so many words: "whenever a
/// user is interacting with the text they will only see the top bar
/// options with all of the text related features". The insert, slide,
/// shape and arrange controls step aside for as long as a typing
/// session is open; there is no second toolbar at the text; and every
/// text op the engine has is composed from the text group's own
/// functions. A setting this preview cannot draw says so in its menu
/// and again in the status line.
#[test]
fn while_typing_the_bar_is_text_only_and_has_every_text_feature() {
    let sync = UI_HTML
        .split("function syncBar() {")
        .nth(1)
        .expect("syncBar");
    let sync = sync.split("\n}\n").next().expect("its body");
    assert!(sync.contains("const textMode = !!typing;"));
    // `hidden` on a bar button has to win over the rule that lays the
    // buttons out, or the two tab buttons stay on screen while typing.
    assert!(UI_HTML.contains("#fmtBar button[hidden] { display: none; }"));
    for hidden in [
        // `apart`: text is being typed, in a shape or in a table's cell.
        "const apart = textMode || cellMode;",
        r#"$("fgInsert").hidden = apart;"#,
        r#"$("optSlide").hidden = apart;"#,
        r#"$("optShape").hidden = apart;"#,
        r#"$("fgShape").hidden = apart || !info || (!!picked1 && NO_FILL_KINDS.includes(picked1.kind));"#,
        r#"$("fgArrange").hidden = apart || !selectedId;"#,
    ] {
        assert!(sync.contains(hidden), "{hidden}");
    }
    for gone in ["textPop", "mtFont", "mtAlign", "placeTextPop"] {
        assert!(
            !UI_HTML.contains(gone),
            "{gone}: one place for text controls, not two"
        );
    }
    let bar = UI_HTML
        .split("// --- The format bar ---")
        .nth(1)
        .expect("the bar's script");
    let bar = bar
        .split("// --- Picking, moving and resizing")
        .next()
        .expect("its end");
    for op in [
        "set_run_style",
        "set_run_font",
        "set_run_highlight",
        "set_run_strike",
        "set_run_caps",
        "set_run_spacing",
        "set_run_baseline",
        "set_run_underline",
        "set_run_hyperlink",
        "set_paragraph_align",
        "set_paragraph_bullet",
        "set_paragraph_level",
        "set_paragraph_line_spacing",
        "set_paragraph_space_before",
        "set_paragraph_space_after",
        "set_paragraph_direction",
        "set_shape_text_anchor",
        "set_shape_autofit",
        "set_shape_text_wrap",
        "set_shape_text_columns",
        "set_shape_text_vertical",
    ] {
        assert!(bar.contains(op), "the text bar should offer {op}");
    }
    let ops = engine_supported_ops();
    for op in [
        "set_run_strike",
        "set_paragraph_level",
        "set_shape_text_vertical",
        "set_run_hyperlink",
    ] {
        assert!(ops.iter().any(|o| o == op), "{op} is the engine's");
    }
    assert!(UI_HTML.contains("not shown in this preview") && UI_HTML.contains("const GAP_NOTE = "));
    for id in [
        "fbStrike",
        "fbSpacing",
        "fbCase",
        "fbBox",
        "fbLink",
        "fbList",
        "fbAlign",
    ] {
        assert_eq!(
            UI_HTML.matches(&format!(r#"<button id="{id}""#)).count(),
            1,
            "{id}"
        );
    }
    // With a shape merely selected the text group shows its few most
    // used controls, so the shape's own still fit; the rest wait for
    // the typing.
    assert!(UI_HTML.contains("#fmtBar:not(.textMode) #fbStrike"));
}
