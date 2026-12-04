//! `xenon-ui` -- the GUI: the page `xenon-viewer` serves, and nothing else.
//!
//! # What is here
//!
//! The page a person sees and works in: its markup, its styles and its
//! script, kept as small files under `page/` and joined into one document
//! at compile time ([`PAGE`]). The tab icon ([`FAVICON_SVG`]) is here too.
//!
//! # What is not here, by rule
//!
//! **This crate has no dependencies** -- not the engine, not the viewer,
//! not a third-party crate. The page reaches the engine in exactly one
//! way: same-origin `fetch` calls to the viewer's `/api/*` endpoints. So
//! nothing in the GUI can call engine code, and nothing in the engine or
//! the server needs to know how the page is built. The workspace's layer
//! check (`crates/xenon-core/tests/layer_check.rs`) holds both halves: this
//! crate may depend on nothing, and only `xenon-viewer` may depend on it.
//! `docs/decisions/arch-001-ui-crate.md` records why.
//!
//! # How the page is put together
//!
//! [`PAGE`] is the files of `page/` joined in the order listed below, with
//! the few tags that hold them together written between them. There is no
//! build step and no bundler: the order of that list is the order of the
//! page. The script files share one `<script>` element, so a function in
//! one file may call a function in any other, and a top-level `let` or
//! `const` must come before the first top-level statement that reads it.
//!
//! The SPEC-09 invariants the page holds (VV-INV-1 engine pixels only,
//! VV-INV-2 local-only, VV-INV-3 report verbatim) are stated at the top of
//! `page/head.html` and pinned by this crate's tests and the viewer's.

/// The page, compiled in: one self-contained HTML document.
///
/// Serving it from disk would make the viewer depend on its own source
/// layout at runtime; compiling it in keeps `xenon-viewer` a single
/// artifact, which is also what VV-INV-2's "loads no external resource"
/// posture wants.
pub const PAGE: &str = concat!(
    include_str!("../page/head.html"),
    "<style>\n",
    include_str!("../page/css/base.css"),
    include_str!("../page/css/strip.css"),
    include_str!("../page/css/stage.css"),
    include_str!("../page/css/home.css"),
    include_str!("../page/css/report.css"),
    include_str!("../page/css/about.css"),
    include_str!("../page/css/format-bar.css"),
    include_str!("../page/css/menus.css"),
    include_str!("../page/css/typing.css"),
    include_str!("../page/css/canvas.css"),
    include_str!("../page/css/table.css"),
    include_str!("../page/css/panel.css"),
    include_str!("../page/css/modal.css"),
    include_str!("../page/css/versions.css"),
    include_str!("../page/css/present.css"),
    include_str!("../page/css/icons.css"),
    "</style>\n</head>\n<body>\n\n",
    include_str!("../page/markup/header.html"),
    include_str!("../page/markup/format-bar.html"),
    include_str!("../page/markup/main.html"),
    include_str!("../page/markup/home.html"),
    include_str!("../page/markup/about.html"),
    include_str!("../page/markup/popups.html"),
    include_str!("../page/markup/icons.html"),
    "<script>\n",
    include_str!("../page/js/state.js"),
    include_str!("../page/js/icons.js"),
    include_str!("../page/js/deck.js"),
    include_str!("../page/js/strip.js"),
    include_str!("../page/js/stage.js"),
    include_str!("../page/js/zoom.js"),
    include_str!("../page/js/verify.js"),
    include_str!("../page/js/wiring-main.js"),
    include_str!("../page/js/home.js"),
    include_str!("../page/js/google-import.js"),
    include_str!("../page/js/deck-lifecycle.js"),
    include_str!("../page/js/picker.js"),
    include_str!("../page/js/edit-state.js"),
    include_str!("../page/js/save-here.js"),
    include_str!("../page/js/options-panel.js"),
    include_str!("../page/js/post-edit.js"),
    include_str!("../page/js/shapes.js"),
    include_str!("../page/js/panel-fields.js"),
    include_str!("../page/js/colours.js"),
    include_str!("../page/js/proof.js"),
    include_str!("../page/js/typing-state.js"),
    include_str!("../page/js/typing-field.js"),
    include_str!("../page/js/typing-pending.js"),
    include_str!("../page/js/format-bar.js"),
    include_str!("../page/js/handles.js"),
    include_str!("../page/js/crop.js"),
    include_str!("../page/js/drag.js"),
    include_str!("../page/js/lift.js"),
    include_str!("../page/js/multi-select.js"),
    include_str!("../page/js/history.js"),
    include_str!("../page/js/transition-preview.js"),
    include_str!("../page/js/insert.js"),
    include_str!("../page/js/themes.js"),
    include_str!("../page/js/insert-diagram.js"),
    include_str!("../page/js/draw-tool.js"),
    include_str!("../page/js/pictures.js"),
    include_str!("../page/js/draw-drag.js"),
    include_str!("../page/js/panel-ops.js"),
    include_str!("../page/js/slide-ops.js"),
    include_str!("../page/js/strip-drag.js"),
    include_str!("../page/js/ops-helpers.js"),
    include_str!("../page/js/slide-panel.js"),
    include_str!("../page/js/notes-strip.js"),
    include_str!("../page/js/shape-panel.js"),
    include_str!("../page/js/slide-level-ops.js"),
    include_str!("../page/js/new-slide.js"),
    include_str!("../page/js/prompts.js"),
    include_str!("../page/js/table-cells.js"),
    include_str!("../page/js/table-chrome.js"),
    include_str!("../page/js/save-sheet.js"),
    include_str!("../page/js/title.js"),
    include_str!("../page/js/save-write.js"),
    include_str!("../page/js/versions.js"),
    include_str!("../page/js/present.js"),
    include_str!("../page/js/presenter.js"),
    include_str!("../page/js/folding.js"),
    include_str!("../page/js/about.js"),
    include_str!("../page/js/wiring-panel.js"),
    include_str!("../page/js/wiring-bar.js"),
    include_str!("../page/js/keyboard.js"),
    "</script>\n</body>\n</html>\n",
);

/// The tab icon: the same violet tile and two-chevron mark the home page,
/// the editor's bar and the About sheet show.
///
/// Served by the viewer from its loopback listener rather than inlined
/// into the page as a `data:` URI, because an SVG has to name its own XML
/// namespace and that namespace is spelled as a URL. It is an identifier,
/// never fetched -- but keeping it out of the page means the page's own
/// "names no off-machine origin" check stays a plain substring test with
/// no exception to explain.
pub const FAVICON_SVG: &str = concat!(
    r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">"##,
    r##"<defs><linearGradient id="g" x1="0" y1="0" x2="1" y2="1">"##,
    r##"<stop offset="0" stop-color="#7c3aed"/><stop offset="1" stop-color="#c084fc"/>"##,
    r##"</linearGradient></defs>"##,
    r##"<rect width="64" height="64" rx="15" fill="url(#g)"/>"##,
    r##"<path d="M17 18 L29 32 L17 46 M47 18 L35 32 L47 46" stroke="#fff" "##,
    r##"stroke-width="7" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"##,
    r##"</svg>"##
);

/// The text of one function of the page's script: from just after its
/// opening line `start` (`"function showSlide(n) {"`) to the line that
/// closes it. `None` when the page has no such line.
///
/// For the tests that pin how a feature is built -- this crate's own and
/// the viewer's -- so that each does not carry its own copy of the search.
#[must_use]
pub fn function_body(start: &str) -> Option<&'static str> {
    let rest = PAGE.split(start).nth(1)?;
    rest.split("\n}\n").next()
}
