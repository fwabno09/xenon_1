//! A held shape follows the pointer: the slide in layers (`lift.js`),
//! and the previews of a shape being resized.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use xenon_ui::PAGE;

/// The text of one function of the page's script, by its opening line.
fn body(start: &str) -> &'static str {
    xenon_ui::function_body(start).unwrap_or_else(|| panic!("{start} is in the page"))
}

/// **What moves under the pointer is the shape, not its outline.** While
/// a shape was dragged only a box moved, and the shape jumped to it when
/// the drag ended and the engine had drawn the slide again. Now the
/// engine hands the page the slide without the held shapes and the held
/// shapes by themselves, the page lays one over the other and moves the
/// second -- so every pixel that moves is still the engine's (VV-INV-1):
/// the page has no drawing surface and paints nothing of its own.
#[test]
fn a_dragged_shape_is_the_engines_own_picture_of_it_moved() {
    // The layers are pictures, in the order they lie.
    assert!(PAGE.contains(
        r#"<div id="liftLayer" hidden aria-hidden="true"><img id="liftBack" alt="" draggable="false"><img id="liftHeld" alt="" draggable="false"><img id="liftAbove" alt="" draggable="false"></div>"#
    ));
    assert!(
        !PAGE.contains("<canvas") && !PAGE.contains("getContext("),
        "still no drawing surface"
    );
    // Asked of the engine, and only ever shown: every source is a blob of
    // what the server returned.
    let want = body("async function wantLift(asked) {");
    assert!(want.contains(
        "await fetch(`/api/lift?n=${mine.slide}&scale=${scale}&ids=${ids.join(\",\")}&above=${over.join(\",\")}`)"
    ));
    let picture = body("async function liftPicture(key, layer) {");
    assert!(picture.contains("const url = URL.createObjectURL(await res.blob());"));
    let show = body("function showLift() {");
    assert!(show.contains(r#"$("liftBack").src = lift.urls.back;"#));
    assert!(show.contains("held.src = lift.urls.held;"));
    // Moved, turned and (a picture) resized by a transform; nothing else.
    let paint = body("function paintLift(d) {");
    assert!(paint.contains(
        "held.style.transform = `translate(${px(d.dx, true)}px, ${px(d.dy, false)}px)`;"
    ));
    assert!(paint.contains("rotate(${now.deg}deg) scale(${kx}, ${ky}) rotate(${-was.deg}deg)"));
    // Stretching a picture of text is not showing its text refitted: a
    // shape that is not a picture is previewed by the engine instead.
    let fits = body("function liftFits(d) {");
    assert!(fits.contains(r#"return d.mode === "size" && d.items[0].kind === "pic";"#));
    assert!(paint.contains(r#"if (d.mode === "size" || d.mode === "end") previewDrag(d);"#));
}

/// **The layers are of the document as it is, or they are not used.**
/// Every applied edit moves the document on (`docRev`); layers of an
/// earlier document are never put on the stage, and the ones on it come
/// off the moment the engine's picture of the finished edit is there.
#[test]
fn layers_never_outlive_the_document_they_are_of() {
    assert!(body("function noteEdited() {").starts_with(
        "
  docRev++;"
    ));
    let fits = body("function liftFits(d) {");
    assert!(fits.contains(
        r#"if (!lift || lift.state !== "ready" || lift.rev !== docRev || lift.slide !== current) return false;"#
    ));
    let end = body("async function dragEnd() {");
    let sent = end
        .find("await postEdit({ ops }, label)")
        .expect("the edit");
    let hidden = end
        .find("if (!drag) hideLift();")
        .expect("the layers come off");
    assert!(sent < hidden, "after the engine's picture is on the stage");
    assert!(body("function cancelDrag() {").contains("hideLift();"));
    assert!(body("function leaveSlide(readShapes) {").contains(
        "dropLift();
  hideLift();"
    ));
    assert!(body("function applyDeck(state) {").starts_with(
        "
  docRev++;
  dropLift();
  hideLift();"
    ));
}

/// **Ready before the press.** The layers take the engine about a tenth
/// of a second; fetched when the pointer comes to rest on a shape (and
/// for the selection, after each edit), they are there when a drag
/// starts. On a slide that is slow to draw they are not fetched ahead.
#[test]
fn the_layers_are_fetched_when_the_pointer_rests_on_a_shape() {
    assert!(PAGE.contains(r#"d.addEventListener("pointerenter", () => hoverLift(id));"#));
    let hover = body("function hoverLift(id) {");
    assert!(hover.contains(
        "if (lastRenderMs > 350 || drag || marq || typing || cellTyping || cropping || drawKind) return;"
    ));
    assert!(body("function hitDown(e, id) {").contains("wantLift(drag.items.map((it) => it.id));"));
    assert!(body("async function selectShape(id, quiet) {").contains("scheduleLift();"));
}

/// **A drag is painted once a frame**, however often the pointer reports
/// moving, and reads nothing back from the page while it does: where the
/// slide is on screen is measured when the drag begins.
#[test]
fn a_drag_is_painted_once_a_frame_without_measuring_the_page() {
    let ask = body("function askDragPaint() {");
    assert!(ask.contains("if (dragPaintAsked) return;"));
    assert!(ask.contains("requestAnimationFrame(paint);"));
    assert!(
        ask.contains("setTimeout(paint, 50);"),
        "a page that is not being painted still follows"
    );
    assert!(body("function hitDown(e, id) {")
        .contains(r#"rect: box, stageRect: $("stageView").getBoundingClientRect(),"#));
    let frame = body("function paintFrame() {");
    assert!(frame.contains(
        r#"const r = dragged && d.rect ? d.rect : $("overlay").getBoundingClientRect();"#
    ));
}

/// **Every press of an arrow key moves the shape, however fast they
/// come.** Measured before: eight quick presses moved a picture one step.
/// Each press sent its own edit, worked out from where the page last
/// heard the shape was, and presses that outran the engine's answers all
/// started from the same place. Now a press moves the shape on the page
/// at once -- its outline, and its own picture when the layers are in
/// hand -- and the engine is sent one edit at a time, each carrying
/// wherever the keys have got to, with the slide drawn once at the end.
/// The run is one step for Undo.
#[test]
fn every_arrow_key_press_moves_the_shape() {
    let nudge = body("function keyNudge(dx, dy, big) {");
    assert!(
        nudge.contains("const was = nudgeRun.at.get(it.id) || it.off;"),
        "a press starts from where the last press left the shape, not from the engine's last word"
    );
    assert!(
        nudge.contains("nudgeRun.at.set(it.id, { x: was.x + dx * step, y: was.y + dy * step });")
    );
    assert!(
        nudge.contains(
            "paintNudge();
  pumpNudge();"
        ),
        "shown, then sent"
    );
    assert!(
        !nudge.contains("postEdit("),
        "not an edit and a redraw per press"
    );
    let pump = body("async function pumpNudge() {");
    assert!(
        pump.starts_with(
            "
  if (nudgeRun.busy) return;"
        ),
        "one edit at a time"
    );
    assert!(
        pump.contains(r#"sendTxn(ops, "nudge", nudgeRun.group)"#),
        "one step for Undo"
    );
    let sent = pump.find("sendTxn(").expect("the edits");
    let drawn = pump.find("await refreshAfterEdits();").expect("the redraw");
    assert!(
        pump.contains("if (want === sent) {") && drawn < sent,
        "drawn only once nothing newer is waiting"
    );
    assert!(pump.contains("if (!drag) hideLift();"));
    // The shape's own picture goes with it.
    assert!(
        body("function paintNudge() {").contains(r#"$("liftHeld").style.transform = `translate("#)
    );
}
