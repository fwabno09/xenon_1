//! xenon-layout: SPEC-04 Layout Resolution and Text Shaping.
//! Read the owning spec + its Appendix K recipes before implementing.
//!
//! Landed so far (raster v0 slice): the single rounding site
//! ([`math::round_emu`], App K B.46); axis-aligned group-flatten geometry
//! resolution with no rotation *composition*
//! ([`geometry::resolve_shape_rects`], LR-A6 scale/translate half only —
//! it does now carry each shape's own declared `a:xfrm@rot` alongside the
//! resolved rect, and [`geometry::ResolvedRect::rotated_aabb`] turns that
//! pair into the shape's rotated bounding box for SPEC-06's off-slide
//! rule, but an ancestor group's rotation is still not folded in); and
//! the full B.6 transform math —
//! [`affine::Affine2Fx`] (shape-local rotate/flip about center, the
//! group-child coordinate remap, and nested-group composition,
//! outermost-last) plus [`scene::resolve_scene`], which flattens a part's
//! shape tree into a z-ordered `Vec<ResolvedShape>` carrying the fully
//! composed transform (ancestor groups' rotation *and* scale/translate,
//! not just the latter). `geometry`/`affine`+`scene` are two independent
//! implementations of the same LR-A6 algorithm at different fidelity
//! (no-rotation vs. full); `affine`/`scene` is the one that discharges
//! this iteration's brief in full — see `docs/PROGRESS.md` for why both
//! landed side by side. [`scene::resolve_scene_with_chain`] adds
//! placeholder position/size **inheritance** through a caller-supplied
//! slideLayout/slideMaster chain (`xenon-core::render` drives the IO-A1
//! rels navigation to find those parts). Text *shaping* (single-run,
//! left-to-right only — see [`shape`]'s own doc comment) landed with
//! dep-intake-004, proven at the library level, not yet reachable from
//! any render entry point. Theme *color*/font resolution, autofit, and
//! the preset-geometry evaluator are not yet implemented. Script
//! itemization (SPEC-04 LR-A3 step 2's script half, UAX #24 — see
//! [`itemize`]) landed with dep-intake-005. BiDi (UAX #9 paragraph
//! embedding-level resolution, LR-A9 step 2 — see [`bidi`]) landed with
//! dep-intake-006: a paragraph's own base level (explicit `@rtl` or the
//! first-strong heuristic) plus its text split into maximal same-level
//! runs. [`runs::itemize_text_runs`] now joins script and BiDi itemization
//! into the one combined run set LR-A3 step 2 actually specifies (the
//! common refinement of both inputs' own boundaries). UAX #14 line-break-
//! opportunity enumeration (LR-A3 step 4's first clause, LR-REQ-7a — see
//! [`linebreak`]) landed with dep-intake-007: this already resolves most of
//! spec16.tex's own JIS-derived kinsoku set for free (Unicode's own
//! `Line_Break` property already classifies most of it correctly), but not
//! that spec's own *additional* tailoring on top of the bare algorithm
//! (still open). [`segment::segment_text`] now joins those break
//! opportunities onto [`runs::itemize_text_runs`]'s own run set (one
//! [`segment::RunBreaks`] per run, carrying that run's own interior/
//! trailing break opportunities) — LR-A4 face-resolution joins into the
//! run boundaries remain open (needs the still-deferred font-bundling
//! decision); so does actual BiDi visual reordering (UAX #9 L1-L4 — LR-A3
//! step 4's own later "reorder per line" step). [`fill::greedy_fill_lines`]
//! now lands LR-A3 step 5's own greedy first-fit fill (LR-REQ-7b) and
//! [`fill::justify_deltas`] step 6's justification (LR-REQ-8), both over
//! [`fill::measure_segmentation`]'s own flattening of a
//! [`segment::TextSegmentation`] into measured tokens — vertical stacking
//! (`lnSpc`, needs real font metrics) and BiDi reorder-per-line remain
//! open (see `fill`'s own doc comment for the latter's later, separate
//! landing). Step 7 (tabs, LR-A10) now has its own position-and-alignment
//! primitive — [`tabs::next_tab_stop`]/[`tabs::place_line_with_tabs`],
//! explicit `a:tabLst` stops first, `@defTabSz`/914400 EMU default
//! fallback otherwise, *and* per-stop `@algn` (`left`/`center`/`right`/
//! `decimal`, [`tabs::TabKind`]) now consumed via LR-A10's own "center/
//! right resolve after the following segment is measured (two-pass per
//! line segment)" rule ([`tabs::segment_start_for_kind`]) — proven
//! directly against real tab-bearing `&str` text; it is not yet wired into
//! [`fill::measure_segmentation`]/[`fill::greedy_fill_lines`] upstream of
//! it (see [`tabs`]'s own doc comment for that remaining seam, and for its
//! two documented judgment calls: dot-less `decimal` segments fall back to
//! `right`, and no locale-hint diagnostic is attempted).
//! [`autofit::recompute_font_scale`] lands LR-A5's
//! *recomputation* clause — the integer bisection of `fontScale` over
//! `[25000, 100000]`, its two termination bounds and its round-down to a
//! multiple of 250 — as a pure function over a caller-supplied fit probe.
//! Narrower than "autofit is done", and that module's own doc comment says
//! exactly how: the *measurement* half cannot be supplied from this crate
//! yet (no vertical stacking, hence no stacked height), LR-A5's fidelity
//! *precondition* ("the body's text was not mutated this session") has no
//! signal anywhere in the workspace to test against, `@lnSpcReduction` is
//! out of scope by LR-A5's own "v0.1 adjusts `fontScale` only", `spAutoFit`
//! is untouched, and nothing calls the bisection from a render entry point.
//! Still entirely unimplemented: theme color/font resolution, the
//! preset-geometry evaluator.
#![forbid(unsafe_code)]

pub mod affine;
pub mod autofit;
pub mod bidi;
pub mod color;
pub mod fill;
pub mod geometry;
pub mod itemize;
pub mod linebreak;
pub mod math;
pub mod placeholder;
pub mod runs;
pub mod scene;
pub mod segment;
pub mod shape;
pub mod tabs;
