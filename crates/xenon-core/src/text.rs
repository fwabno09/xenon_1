//! Per-shape text-run resolution (SPEC-04 LR-A3's remaining "reach a
//! render entry point" half, and SPEC-16 FONT-REQ-1's bundled font
//! actually put to use).
//!
//! **Deliberately narrow first slice**, the same posture every other
//! first-round resolver in this crate has taken (`crate::shape_kind`'s
//! rect/ellipse-only `prstGeom` mapping, `crate::theme`'s direct-
//! properties-only stroke styles, …): for each shape, only its `p:txBody`'s
//! **first paragraph's first run** is resolved — no line breaking/
//! wrapping, no bullets, no autofit, no multi-run/multi-paragraph
//! composition. Every run shapes against the one bundled engine font,
//! [`CARLITO_REGULAR`] (SPEC-16 FONT-REQ-1/`docs/decisions/
//! font-intake-001-carlito.md`), **regardless of its own authored
//! `a:latin`/`a:ea`/`a:cs` typeface name** — the same still-open gap
//! [`xenon_layout::shape::resolve_font_bytes_stub`]'s own doc comment
//! names.
//!
//! This module resolves *what* to paint (text, size, color) and shapes
//! it into EMU-space glyph advances ([`ResolvedTextRun::glyphs_emu`]) —
//! it does **not** place those glyphs against a shape's own resolved
//! device-space box. That placement needs the shape's resolved geometry
//! and the caller's own render scale, neither of which this module has
//! access to (`xenon-core::render`'s job, the next ticket in this
//! sequence).

use xenon_layout::color::ResolvedColor;
use xenon_layout::shape::{RustybuzzShaper, ShapedGlyphEmu, Shaper};
use xenon_model::object_id::ObjectId;
use xenon_model::tree::{ColorSpec, ColorValue, Shape, ShapeNode, ShapeTree};
use xenon_raster::glyph::font_summary;

use crate::fonts::CARLITO_REGULAR;
use crate::theme::{
    parse_hex_rgb, preset_color_rgb, resolve_scheme_color_name, ClrMap, ColorScheme,
};

/// ECMA's own `a:rPr@sz` terminal default (`spec01.tex`'s `a:rPr` table:
/// "chain (1800 terminal)") — 18pt. Applied only when a run's own
/// `r_pr.sz_centipt` is absent; this module does not walk the real
/// paragraph/list-style/placeholder chain SPEC-01 names (`a:pPr/
/// a:defRPr`, `p:lstStyle`, the placeholder/layout/master text-style
/// chain) — a narrow-first-slice gap, same "direct properties only,
/// chain resolution is a later ticket" posture
/// [`crate::theme::resolve_slide_stroke_styles`] already takes for
/// `a:ln`'s own cap/join.
pub const DEFAULT_SZ_CENTIPT: i32 = 1800;

/// A sane, always-available fallback when a run's own color can't be
/// resolved at all — opaque black, ECMA's own conventional default text
/// color absent any other authority. Never used to paper over a
/// genuinely resolvable color; see [`resolve_run_color`]'s own doc
/// comment for exactly which cases fall through to this.
pub const DEFAULT_TEXT_COLOR: ResolvedColor = ResolvedColor {
    r: 0,
    g: 0,
    b: 0,
    a: 255,
};

/// One shape's resolved first-paragraph-first-run text (see this
/// module's own doc comment for the exact scope).
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedTextRun {
    /// The owning shape's identity.
    pub shape_id: ObjectId,
    /// The run's own decoded text (`a:t`, refs already resolved,
    /// [`xenon_model::tree::Run::text`]) — `""` is a legal answer (an
    /// empty run, or the paragraph's first run being a line break), kept
    /// rather than filtered out, same "legal, non-error answer" posture
    /// [`xenon_raster::glyph::glyph_outline_exists`] already takes for
    /// its own edge cases.
    pub text: String,
    /// The run's own `a:rPr@sz`, or [`DEFAULT_SZ_CENTIPT`] when absent.
    pub sz_centipt: i32,
    /// The run's own resolved color, or [`DEFAULT_TEXT_COLOR`] when
    /// unresolvable (see [`resolve_run_color`]'s own doc comment for
    /// exactly which `ColorValue` variants this module reaches).
    pub color: ResolvedColor,
    /// Every glyph [`RustybuzzShaper`] produced for [`Self::text`]
    /// against [`CARLITO_REGULAR`] at [`Self::sz_centipt`], already
    /// converted to EMU ([`xenon_layout::shape::ShapedGlyph::to_emu`],
    /// SPEC-04 LR-A3 step 3) — **relative pen advances from an implicit
    /// `(0, 0)` origin, not yet placed against the shape's own resolved
    /// device-space box** (see this module's own doc comment).
    pub glyphs_emu: Vec<ShapedGlyphEmu>,
}

/// Resolve a run's own `a:rPr/a:solidFill`'s base color. Covers
/// [`ColorValue::Srgb`] (direct hex), [`ColorValue::Scheme`] (via
/// `clr_map`/`scheme`, the same [`resolve_scheme_color_name`] the
/// shape-fill resolvers already use), [`ColorValue::Preset`], and
/// [`ColorValue::Sys`] (its own `last_clr` hex fallback — no live
/// system-color source, same posture every other `sysClr` reader in
/// this crate already takes). [`ColorValue::Hsl`]/[`ColorValue::ScRgb`]
/// are **not** reached (`None`) — a documented, narrow-first-slice gap,
/// not a parse failure; no LR-A2 transform-op chain is applied even
/// when the base resolves (`ColorSpec` itself carries no transform-op
/// children in the typed model — see that type's own doc comment for
/// why). `None` on no `a:rPr`/no `a:solidFill`/an unresolvable base;
/// callers substitute [`DEFAULT_TEXT_COLOR`] themselves — never
/// fabricated here.
#[must_use]
pub fn resolve_run_color(
    color_spec: Option<&ColorSpec>,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Option<ResolvedColor> {
    let rgb = match &color_spec?.value {
        ColorValue::Srgb(hex) => parse_hex_rgb(hex),
        ColorValue::Scheme(name) => resolve_scheme_color_name(name, clr_map, scheme),
        ColorValue::Preset(name) => preset_color_rgb(name),
        ColorValue::Sys { last_clr, .. } => last_clr.as_deref().and_then(parse_hex_rgb),
        ColorValue::Hsl { .. } | ColorValue::ScRgb { .. } => None,
    }?;
    Some(ResolvedColor {
        r: rgb.r,
        g: rgb.g,
        b: rgb.b,
        a: 255,
    })
}

/// Resolve every shape's own first-paragraph-first-run text (recurses
/// into groups, same convention as
/// [`crate::shape_kind::slide_path_kinds`]/[`crate::shape_kind::
/// slide_unpaintable_ids`]). A shape with no `p:txBody`, an empty
/// `paragraphs` list, or an empty first paragraph's `runs` list simply
/// has no entry — never a fabricated empty run.
#[must_use]
pub fn resolve_slide_text_runs(
    tree: &ShapeTree,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
) -> Vec<ResolvedTextRun> {
    // The bundled font never varies within a call (always Carlito, this
    // module's own narrow-slice posture), so its upem is read once
    // up-front rather than once per shape.
    let (upem, _glyph_count) = font_summary(CARLITO_REGULAR).unwrap_or((0, 0));
    let mut out = Vec::new();
    collect_text_runs(&tree.shapes, clr_map, scheme, upem, &mut out);
    out
}

fn collect_text_runs(
    nodes: &[ShapeNode],
    clr_map: &ClrMap,
    scheme: &ColorScheme,
    upem: u16,
    out: &mut Vec<ResolvedTextRun>,
) {
    for node in nodes {
        match node {
            ShapeNode::Shape(s) | ShapeNode::Connector(s) => {
                if let Some(run) = resolve_shape_text_run(s, clr_map, scheme, upem) {
                    out.push(run);
                }
            }
            ShapeNode::Group(g) => collect_text_runs(&g.children, clr_map, scheme, upem, out),
            ShapeNode::Picture(_) | ShapeNode::GraphicFrame(_) => {}
        }
    }
}

fn resolve_shape_text_run(
    shape: &Shape,
    clr_map: &ClrMap,
    scheme: &ColorScheme,
    upem: u16,
) -> Option<ResolvedTextRun> {
    let body = shape.body.as_ref()?;
    let para = body.paragraphs.first()?;
    let run = para.runs.first()?;
    let sz_centipt = run
        .r_pr
        .as_ref()
        .and_then(|p| p.sz_centipt)
        .unwrap_or(DEFAULT_SZ_CENTIPT);
    let color = run
        .r_pr
        .as_ref()
        .and_then(|p| resolve_run_color(p.color.as_ref(), clr_map, scheme))
        .unwrap_or(DEFAULT_TEXT_COLOR);
    // Real, bundled font bytes always parse (proven by `crate::fonts`'s
    // own tests) -- `?` here is REL-REQ-5 discipline, not an expected
    // path, the same posture `RustybuzzShaper::shape`'s own doc comment
    // states for its `None` case.
    let shaped = RustybuzzShaper.shape(CARLITO_REGULAR, &run.text)?;
    let glyphs_emu = shaped
        .glyphs
        .iter()
        .map(|g| g.to_emu(i64::from(sz_centipt), upem))
        .collect();
    Some(ResolvedTextRun {
        shape_id: shape.id,
        text: run.text.clone(),
        sz_centipt,
        color,
        glyphs_emu,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use xenon_model::tree::{ChildRef, Paragraph, Run, RunKind, RunProps, SpPr, TextBody};
    use xenon_xml::emit::UnknownBag;

    fn at() -> ChildRef {
        ChildRef {
            ordinal: 0,
            node: 0,
        }
    }

    fn run_with(text: &str, r_pr: Option<RunProps>) -> Run {
        Run {
            kind: RunKind::Text,
            text: text.to_string(),
            t: None,
            r_pr,
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        }
    }

    fn para_with_runs(runs: Vec<Run>) -> Paragraph {
        Paragraph {
            props: None,
            runs,
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        }
    }

    fn shape_with_body(id_key: &str, body: Option<TextBody>) -> ShapeNode {
        ShapeNode::Shape(Shape {
            id: ObjectId::from_key(id_key),
            cnvpr_id: 1,
            name: String::new(),
            ph: None,
            sp_pr: Some(SpPr {
                xfrm: None,
                unknown_attrs: vec![],
                unknown: UnknownBag::default(),
                at: at(),
            }),
            body,
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        })
    }

    fn text_body(paragraphs: Vec<Paragraph>) -> TextBody {
        TextBody {
            body_pr: None,
            paragraphs,
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        }
    }

    fn empty_clr_map_and_scheme() -> (ClrMap, ColorScheme) {
        (ClrMap::default(), ColorScheme::default())
    }

    #[test]
    fn resolve_slide_text_runs_skips_shapes_with_no_txbody_or_empty_text() {
        let (clr_map, scheme) = empty_clr_map_and_scheme();
        let tree = ShapeTree {
            shapes: vec![
                shape_with_body("a#1", None),
                shape_with_body("a#2", Some(text_body(vec![]))),
                shape_with_body("a#3", Some(text_body(vec![para_with_runs(vec![])]))),
            ],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        assert!(resolve_slide_text_runs(&tree, &clr_map, &scheme).is_empty());
    }

    #[test]
    fn resolve_slide_text_runs_shapes_the_first_runs_real_text() {
        let (clr_map, scheme) = empty_clr_map_and_scheme();
        let body = text_body(vec![para_with_runs(vec![run_with("Hello", None)])]);
        let tree = ShapeTree {
            shapes: vec![shape_with_body("a#1", Some(body))],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let runs = resolve_slide_text_runs(&tree, &clr_map, &scheme);
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].shape_id, ObjectId::from_key("a#1"));
        assert_eq!(runs[0].text, "Hello");
        assert_eq!(runs[0].sz_centipt, DEFAULT_SZ_CENTIPT);
        assert_eq!(runs[0].color, DEFAULT_TEXT_COLOR);
        assert_eq!(
            runs[0].glyphs_emu.len(),
            5,
            "one glyph per ASCII letter, no ligatures for plain Latin text"
        );
        assert!(
            runs[0].glyphs_emu.iter().all(|g| g.x_advance > 0),
            "real shaped glyphs must have a positive EMU advance"
        );
    }

    #[test]
    fn resolve_slide_text_runs_uses_the_runs_own_size_when_present() {
        let (clr_map, scheme) = empty_clr_map_and_scheme();
        let r_pr = RunProps {
            sz_centipt: Some(4400),
            bold: None,
            italic: None,
            underline: None,
            strike: None,
            tracking_centipt: None,
            baseline_pct1000: None,
            caps: None,
            lang: None,
            alt_lang: None,
            latin: None,
            ea: None,
            cs: None,
            color: None,
            highlight: None,
            hlink_rel: None,
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let body = text_body(vec![para_with_runs(vec![run_with("A", Some(r_pr))])]);
        let tree = ShapeTree {
            shapes: vec![shape_with_body("a#1", Some(body))],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let runs = resolve_slide_text_runs(&tree, &clr_map, &scheme);
        assert_eq!(runs[0].sz_centipt, 4400);
        // Larger size -> larger EMU advance, at the same font/glyph.
        let small_body = text_body(vec![para_with_runs(vec![run_with("A", None)])]);
        let small_tree = ShapeTree {
            shapes: vec![shape_with_body("a#2", Some(small_body))],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let small_runs = resolve_slide_text_runs(&small_tree, &clr_map, &scheme);
        assert!(runs[0].glyphs_emu[0].x_advance > small_runs[0].glyphs_emu[0].x_advance);
    }

    #[test]
    fn resolve_slide_text_runs_descends_into_groups() {
        let (clr_map, scheme) = empty_clr_map_and_scheme();
        let body = text_body(vec![para_with_runs(vec![run_with("nested", None)])]);
        let group = ShapeNode::Group(xenon_model::tree::GroupShape {
            id: ObjectId::from_key("g#1"),
            cnvpr_id: 1,
            name: String::new(),
            grp_sp_pr: None,
            children: vec![shape_with_body("a#1", Some(body))],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        });
        let tree = ShapeTree {
            shapes: vec![group],
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        };
        let runs = resolve_slide_text_runs(&tree, &clr_map, &scheme);
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].shape_id, ObjectId::from_key("a#1"));
    }

    #[test]
    fn resolve_run_color_reads_direct_srgb() {
        let (clr_map, scheme) = empty_clr_map_and_scheme();
        let spec = ColorSpec {
            value: ColorValue::Srgb("FF00AA".to_string()),
            at: at(),
        };
        let resolved = resolve_run_color(Some(&spec), &clr_map, &scheme).expect("valid hex");
        assert_eq!(
            resolved,
            ResolvedColor {
                r: 0xFF,
                g: 0x00,
                b: 0xAA,
                a: 255
            }
        );
    }

    #[test]
    fn resolve_run_color_none_for_scheme_color_with_no_theme() {
        let (clr_map, scheme) = empty_clr_map_and_scheme();
        let spec = ColorSpec {
            value: ColorValue::Scheme("accent1".to_string()),
            at: at(),
        };
        assert_eq!(
            resolve_run_color(Some(&spec), &clr_map, &scheme),
            None,
            "an empty ClrMap/ColorScheme has no accent1 slot to resolve against"
        );
    }

    #[test]
    fn resolve_run_color_none_for_hsl_and_scrgb() {
        let (clr_map, scheme) = empty_clr_map_and_scheme();
        let hsl = ColorSpec {
            value: ColorValue::Hsl {
                hue: 0,
                sat: 0,
                lum: 0,
            },
            at: at(),
        };
        let scrgb = ColorSpec {
            value: ColorValue::ScRgb { r: 0, g: 0, b: 0 },
            at: at(),
        };
        assert_eq!(resolve_run_color(Some(&hsl), &clr_map, &scheme), None);
        assert_eq!(resolve_run_color(Some(&scrgb), &clr_map, &scheme), None);
    }

    #[test]
    fn resolve_run_color_none_when_absent() {
        let (clr_map, scheme) = empty_clr_map_and_scheme();
        assert_eq!(resolve_run_color(None, &clr_map, &scheme), None);
    }
}
