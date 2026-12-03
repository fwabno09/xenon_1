//! How large the slide is shown: fitted to the window, or at a size of
//! the user's choosing -- and drawn sharp at either.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use xenon_ui::PAGE;

/// The text of one function of the page's script, by its opening line.
fn body(start: &str) -> &'static str {
    xenon_ui::function_body(start).unwrap_or_else(|| panic!("{start} is in the page"))
}

/// **The slide fills the window.** It used to stop at the size of its own
/// picture -- 960 pixels across for a ten-inch slide -- and sit small in
/// the middle of a large window. Fitted, which is how every deck opens,
/// it is as large as its room allows; the room scrolls only when the slide
/// has been made larger than fits, and then the slide's size is the one
/// it was given, so a scrollbar cannot change it.
#[test]
fn the_slide_fills_its_room_and_the_room_scrolls_only_when_zoomed() {
    let view = PAGE
        .split("  #stageView {\n")
        .nth(1)
        .expect("the room's rule");
    let view = view.split('}').next().expect("a closed rule");
    assert!(
        view.contains("overflow: clip; container-type: size;"),
        "{view}"
    );
    assert!(PAGE.contains("#stage.zoomed #stageView { overflow: auto; }"));
    assert!(PAGE.contains("#stage.zoomed #canvasWrap { width: var(--zoom-w, 960px); }"));
    assert!(
        PAGE.contains("#stageView > * { margin: auto; flex: none; }"),
        "centred by its margins: centring by alignment puts the top and left of a slide \
         larger than the room out of reach"
    );
    assert!(
        !PAGE.contains("max-width: 100%; max-height: 100%; line-height: 0;"),
        "the slide is no longer held to the size of its picture"
    );
    // Every deck opens fitted, at its own slide's shape.
    let open = body("function applyDeck(state) {");
    assert!(
        open.contains("zoom = null;\n  $(\"stage\").classList.remove(\"zoomed\");\n  sizeStage();")
    );
    assert!(body("function sizeStage() {")
        .contains(r#"$("stage").style.setProperty("--slide-w", String(slideCx));"#));
}

/// **Zoom: two buttons and a dropdown under the slide, three keys, and
/// Ctrl with the wheel.** One dropdown for the family of sizes, which
/// says the size in force; + and - step; 0 fits again. The wheel keeps
/// the point under the pointer where it is, and takes the browser's own
/// zoom (which would resize the whole page) for the slide.
#[test]
fn zoom_is_a_step_a_choice_a_key_or_the_wheel() {
    for needed in [
        r#"<div id="zoomBar" hidden>"#,
        r#"<button id="zoomOut" type="button""#,
        r#"<button id="zoomMenu" type="button" aria-haspopup="menu""#,
        r#"<button id="zoomIn" type="button""#,
        r#"$("zoomOut").addEventListener("click", () => zoomStep(-1));"#,
        r#"$("zoomIn").addEventListener("click", () => zoomStep(1));"#,
        r#"$("zoomMenu").addEventListener("click", openZoomMenu);"#,
        r#"$("stageView").addEventListener("wheel", zoomWheel, { passive: false });"#,
        r#"case "+": case "=": zoomStep(1); break;"#,
        r#"case "-": zoomStep(-1); break;"#,
        r#"case "0": setZoom(null); break;"#,
        r#""0": () => setZoom(null),"#,
    ] {
        assert!(PAGE.contains(needed), "missing: {needed}");
    }
    let set = body("function setZoom(z, anchor) {");
    assert!(
        set.starts_with("\n  if (slideCount === 0 || drag || marq) return;"),
        "never while something is held"
    );
    assert!(set.contains("zoom = z === null ? null : Math.min(ZOOM_MAX, Math.max(ZOOM_MIN, z));"));
    // The same point of the slide under the same point of the window.
    assert!(set.contains("view.scrollLeft += now.left + fx * now.width - at.x;"));
    assert!(set.contains("view.scrollTop += now.top + fy * now.height - at.y;"));
    let wheel = body("function zoomWheel(e) {");
    assert!(wheel.starts_with("\n  if (!(e.ctrlKey || e.metaKey) || slideCount === 0) return;"));
    assert!(wheel.contains("e.preventDefault();"));
    assert!(wheel.contains("setZoom(shownZoom() * k, { x: e.clientX, y: e.clientY });"));
    let menu = body("function openZoomMenu() {");
    assert!(menu.contains(r#"label: "Fit the window", ic: "zoomFit""#));
    assert!(body("function paintZoom() {").contains(r#"zoom === null ? "Fit""#));
}

/// **Shown large, the slide is drawn sharp -- and an edit is still seen
/// at once.** The picture is asked for at the scale that gives the screen
/// a picture pixel for each of its own, from a short list of scales and
/// within a limit on its size. Measured on a slide with a large picture:
/// 75 ms at the slide's real size, 0.18 s at one and a half times, 0.6 s
/// at three times. So what is shown the moment something changes is drawn
/// no finer than is quick; the sharp picture follows when things have
/// been still, and only if it is of the same slide of the same document.
/// The layers of a drag are at the quick scale too, so that neither
/// picking a shape up nor letting it go changes how the slide looks.
#[test]
fn a_slide_shown_large_is_drawn_sharp_and_an_edit_is_still_seen_at_once() {
    assert!(PAGE.contains("const STAGE_SCALES = [1, 1.25, 1.5, 2, 2.5, 3];"));
    assert!(PAGE.contains("const QUICK_MAX_SCALE = 1.5;"));
    let want = body("function wantedScale() {");
    assert!(want.contains("const need = shownZoom() * (window.devicePixelRatio || 1);"));
    assert!(
        want.contains("if (s > most) break;"),
        "within the limit on its size"
    );
    assert!(
        want.contains("if (s >= need) break;"),
        "no finer than the screen can show"
    );

    let draw = body("async function drawSlide(refresh) {");
    assert!(draw.contains("const scale = Math.min(want, QUICK_MAX_SCALE);"));
    assert!(draw.contains("await fetch(`/api/slide?n=${current}&scale=${scale}`)"));
    assert!(draw.contains("if (scale < want) {"));
    assert!(draw.contains("stageResizeTimer = setTimeout(sharpenSlide, 160);"));

    let sharpen = body("async function sharpenSlide() {");
    assert!(
        sharpen.contains("if (want <= (Number(img.dataset.scale) || 1)) return;"),
        "only ever for a sharper picture"
    );
    assert!(sharpen
        .contains("const still = () => seq === slideSeq && slide === current && rev === docRev;"));
    assert_eq!(
        sharpen.matches("still()").count(),
        2,
        "checked when it arrives and when it is ready"
    );

    assert!(
        body("function liftScale() {").contains("return Math.min(wantedScale(), QUICK_MAX_SCALE);")
    );
    // A size change puts right what is drawn in pixels and asks again.
    let resized = body("function stageResized() {");
    assert!(resized.contains("paintOverlay();") && resized.contains("dropLift();"));
    assert!(resized.contains("stageResizeTimer = setTimeout(sharpenSlide, 160);"));
    assert!(PAGE.contains("new ResizeObserver(stageResized).observe($(\"stageView\"));"));
}

/// **A held shape stays under the pointer when the room scrolls**, and
/// held at the room's edge it brings more of a zoomed-in slide into view:
/// a shape can be carried to where it could not be seen when it was
/// picked up.
#[test]
fn a_held_shape_stays_under_the_pointer_when_the_room_scrolls() {
    let scrolled = body("function stageScrolled() {");
    assert!(scrolled.contains("d.x0 += dx;") && scrolled.contains("d.y0 += dy;"));
    assert!(scrolled.contains("d.rect = r;"));
    assert!(PAGE.contains(r#"$("stageView").addEventListener("scroll", stageScrolled);"#));
    let edge = body("function edgeScroll() {");
    assert!(
        edge.contains("if (!d || !d.moved || d.toggle || !d.stageRect || zoom === null) return;")
    );
    assert!(edge.contains("stageScrolled();"));
    assert!(edge
        .contains("dragMove({ clientX: d.px, clientY: d.py, shiftKey: d.shift, altKey: d.alt });"));
    assert!(body("function dragMove(e) {")
        .contains("if (zoom !== null && edgeScrollTimer === null) edgeScrollTimer = setTimeout(edgeScroll, 16);"));
    assert!(body("function cancelDrag() {").contains("clearTimeout(edgeScrollTimer);"));
}
