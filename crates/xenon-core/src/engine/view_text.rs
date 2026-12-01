//! `model_view`'s text view: a shape's paragraphs and runs as the engine
//! resolves them.

use super::view_shape::{
    shape_find_rel_target, shape_read_clr_map_for, shape_try_lift_named_part,
    SHAPE_SLIDE_LAYOUT_REL_SUFFIX, SHAPE_SLIDE_MASTER_REL_SUFFIX, SHAPE_THEME_REL_SUFFIX,
};
use super::Engine;
use crate::error::{XnCode, XnError};
use crate::model_view::ShapeSearchResult;
use crate::text::{
    resolve_slide_paragraph_aligns_with_provenance, resolve_slide_paragraph_bullets_with_chain,
    resolve_slide_run_styles, resolve_slide_text_runs_with_chain,
};
use crate::theme::{effective_clr_map, read_color_scheme, read_font_scheme};
use xenon_model::lift::lift_part;
use xenon_raster::backend::TextDecoration;

impl Engine {
    /// The `"text"` query kind's response body (App L C.6.2:
    /// `text{object_id}`; the spec's own worked example pins the exact
    /// field set this reproduces: `paragraphs[].{index, props.{align,
    /// provenance.align}, runs[].{key, text, props.{sz_centipt, b, i, u,
    /// strike, color}}}` — see [`crate::model_view::text_response_json`]'s
    /// own doc comment for the one field that worked example also shows,
    /// `font`, and why this slice omits it rather than fabricating it).
    /// Same object-search loop as [`Engine::model_view_shape`] (every
    /// slide, in presentation order, first `p:sp`/`p:cxnSp` node whose
    /// derived id matches; a real match of a different node kind is
    /// `E_QUERY`, "recognized but not covered by this slice", the same
    /// posture [`crate::model_view::ShapeSearchResult::Unsupported`](crate::model_view::ShapeSearchResult::Unsupported)'s own
    /// doc comment already states) and the same slide->layout->master->
    /// theme chain, plus two chain inputs `"shape"` never needed:
    /// `master_raw` (the master's own **raw** tree — `p:txStyles` lives
    /// outside the typed [`ShapeTree`](xenon_model::tree::ShapeTree) model, [`crate::text::
    /// master_tx_style_algn`]'s own scope) and `presentation_raw`
    /// (`ppt/presentation.xml`'s own raw tree — `p:defaultTextStyle`, the
    /// paragraph-alignment chain's presentation-level terminal fallback,
    /// [`crate::presentation::presentation_raw_tree`]).
    ///
    /// **Every field comes from an already-independently-tested resolver
    /// in [`crate::text`]**, called once over the whole slide and then
    /// filtered to this one shape's own `shape_id` — the same "whole-tree
    /// resolver, filter to one shape" reuse [`crate::render`]'s own hot
    /// per-slide layout path already established for these exact
    /// functions, not a second, shape-scoped copy of any of them:
    /// [`resolve_slide_paragraph_aligns_with_provenance`] for `paragraphs[]
    /// .{index, props.align, provenance.align}` (every paragraph gets an
    /// entry, including one with no runs — see that function's own doc
    /// comment for the full tier list and wire spellings),
    /// [`resolve_slide_text_runs_with_chain`] for `runs[].{key, text,
    /// props.{sz_centipt, color}}` (autofit-scaled size, chain-resolved
    /// color — [`crate::text::ResolvedTextRun`]'s own doc comment), and
    /// [`resolve_slide_run_styles`] for `runs[].props.{b, i, u, strike}`
    /// (direct `a:rPr` properties only, no chain — [`crate::text::
    /// ResolvedRunStyle`]'s own doc comment states that scope explicitly).
    /// The last two are joined on the identical `(shape_id, paragraph_
    /// index, run_index)` triple [`crate::text::resolve_slide_run_styles`]'s
    /// own doc comment proves they always share over the same tree — a run
    /// with no matching style entry (structurally unreachable given that
    /// proof, but not `unwrap`-assumed here) reports every style field at
    /// its own ECMA absent-value default (`false`/`TextDecoration::None`)
    /// rather than panicking.
    ///
    /// **`key`** is the identical `"<hex>:p<N>:r<N>"` grammar
    /// `crate::transaction::parse_run_target` parses back — App L
    /// C.6.2's own "the read surface and the mutation surface share the
    /// same addressing by construction" — built directly from the same
    /// `paragraph_index`/`run_index` pair every joined field above already
    /// carries, never re-derived a second way.
    ///
    /// **Never triggers layout**, unlike App L C.6.2's own Notes for a
    /// `resolved:true` option ("the one lazy trigger"). This slice does
    /// not parse a `"resolved"` field at all — every field it answers
    /// (paragraph alignment, run text/size/color/bold/italic/underline/
    /// strike) is model-level, resolved from the lifted tree and its
    /// slide->layout->master->theme->presentation chain exactly like
    /// [`Engine::model_view_shape`]'s own `xfrm`/`fill`, never from a
    /// laid-out line box. A future slice adding `resolved:true` support
    /// (real line/glyph positions) is exactly the kind of layout-
    /// triggering addition this method's own narrow, disclosed scope
    /// leaves room for without a signature break — see [`Engine::
    /// model_view`]'s own doc comment.
    ///
    /// # Errors
    /// Same as [`Engine::model_view_shape`]: `E_QUERY` when `query_json`
    /// names no `object_id` string field, or when `object_id` matches a
    /// real shape-tree node of a kind this slice does not answer
    /// (`p:pic`/`p:grpSp`/`p:graphicFrame`). `E_UNKNOWN_OBJECT` when
    /// `object_id` matches no shape-tree node on any slide at all.
    pub(super) fn model_view_text(&self, query_json: &str) -> Result<String, XnError> {
        let object_id = crate::model_view::parse_text_query(query_json)?;
        let target_hex = object_id.to_lowercase();

        for part_name in self.ordered_slide_part_names() {
            let Some(part) = self.package.part(&part_name) else {
                continue;
            };
            let Ok(slide_raw) = part.xml(&self.xml_limits) else {
                continue;
            };
            let mut diags = Vec::new();
            let Ok(Some(lifted)) = lift_part(slide_raw, &part_name, &mut diags) else {
                continue;
            };
            let Some(found) = crate::model_view::find_shape_by_id(&lifted.tree.shapes, &target_hex)
            else {
                continue;
            };
            let shape = match found {
                ShapeSearchResult::Shape(s) => s,
                // A picture, a frame or a group holds no text body of its
                // own; one wording for all of them, so a caller keys on one
                // message.
                other => {
                    let label = other.label();
                    return Err(XnError::new(
                        XnCode::Query,
                        "model_view",
                        format!(
                            "object_id {object_id:?} names a {label}, which the \"text\" \
                             query kind does not yet answer"
                        ),
                    ));
                }
            };

            // The slide->layout->master->theme chain, best-effort at every
            // hop -- same posture `model_view_shape` already established.
            let layout_name =
                shape_find_rel_target(&self.package, &part_name, SHAPE_SLIDE_LAYOUT_REL_SUFFIX);
            let layout_tree = layout_name
                .as_deref()
                .and_then(|n| shape_try_lift_named_part(&self.package, n, &self.xml_limits));
            let master_name = layout_name.as_deref().and_then(|ln| {
                shape_find_rel_target(&self.package, ln, SHAPE_SLIDE_MASTER_REL_SUFFIX)
            });
            let master_tree = master_name
                .as_deref()
                .and_then(|n| shape_try_lift_named_part(&self.package, n, &self.xml_limits));
            let theme_name = master_name
                .as_deref()
                .and_then(|m| shape_find_rel_target(&self.package, m, SHAPE_THEME_REL_SUFFIX));
            let theme_raw = theme_name
                .as_deref()
                .and_then(|n| self.package.part(n))
                .and_then(|p| p.xml(&self.xml_limits).ok());
            // `"text"`'s own two extra chain inputs beyond `"shape"`'s: the
            // master's own RAW tree (`p:txStyles`) and the officeDocument
            // part's own raw tree (`p:defaultTextStyle`) -- see this
            // method's own doc comment.
            let master_raw = master_name
                .as_deref()
                .and_then(|n| self.package.part(n))
                .and_then(|p| p.xml(&self.xml_limits).ok());
            let presentation_raw =
                crate::presentation::presentation_raw_tree(&self.package, &self.xml_limits);

            let master_map = master_name
                .as_deref()
                .and_then(|m| shape_read_clr_map_for(&self.package, m, &self.xml_limits))
                .unwrap_or_default();
            let clr_map = effective_clr_map(Some(slide_raw), &master_map);
            let scheme = theme_raw.and_then(read_color_scheme).unwrap_or_default();
            let font_scheme = theme_raw.map(read_font_scheme).unwrap_or_default();

            let aligns = resolve_slide_paragraph_aligns_with_provenance(
                &lifted.tree,
                layout_tree.as_ref(),
                master_tree.as_ref(),
                master_raw,
                presentation_raw,
            );
            let text_runs = resolve_slide_text_runs_with_chain(
                &lifted.tree,
                layout_tree.as_ref(),
                master_tree.as_ref(),
                master_raw,
                Some(slide_raw),
                presentation_raw,
                &clr_map,
                &scheme,
            );
            let run_styles = resolve_slide_run_styles(&lifted.tree, &font_scheme);
            // The same chain the renderer resolves a bullet through, so the
            // view and the picture cannot disagree about which lines have one.
            let bullets = resolve_slide_paragraph_bullets_with_chain(
                &lifted.tree,
                layout_tree.as_ref(),
                master_tree.as_ref(),
                master_raw,
            );

            let mut paragraphs: Vec<crate::model_view::TextParagraphView> = aligns
                .iter()
                .filter(|a| a.shape_id == shape.id)
                .map(|a| crate::model_view::TextParagraphView {
                    index: a.paragraph_index,
                    align: crate::model_view::align_kind_wire_str(a.align),
                    align_provenance: a.provenance.clone(),
                    runs: Vec::new(),
                    bullet: bullets
                        .iter()
                        .find(|b| b.shape_id == shape.id && b.paragraph_index == a.paragraph_index)
                        .and_then(|b| b.kind.as_ref())
                        .map_or(crate::model_view::TextBulletView::None, |kind| match kind {
                            xenon_model::tree::BulletKind::None => {
                                crate::model_view::TextBulletView::None
                            }
                            xenon_model::tree::BulletKind::Char(c) => {
                                crate::model_view::TextBulletView::Char(c.clone())
                            }
                            xenon_model::tree::BulletKind::AutoNum { scheme, .. } => {
                                crate::model_view::TextBulletView::AutoNum(scheme.clone())
                            }
                        }),
                })
                .collect();

            for run in text_runs.iter().filter(|r| r.shape_id == shape.id) {
                let Some(para_view) = paragraphs
                    .iter_mut()
                    .find(|p| p.index == run.paragraph_index)
                else {
                    // Unreachable in practice: `aligns` carries one entry
                    // per real paragraph on this shape (including runless
                    // ones), so every `text_runs` entry's own
                    // `paragraph_index` already has a matching view above.
                    // Skipped, not panicked, per REL-REQ-5.
                    continue;
                };
                let style = run_styles.iter().find(|s| {
                    s.shape_id == shape.id
                        && s.paragraph_index == run.paragraph_index
                        && s.run_index == run.run_index
                });
                para_view.runs.push(crate::model_view::TextRunView {
                    key: format!(
                        "{}:p{}:r{}",
                        shape.id.to_hex(),
                        run.paragraph_index,
                        run.run_index
                    ),
                    text: run.text.clone(),
                    sz_centipt: run.sz_centipt,
                    bold: style.is_some_and(|s| s.bold),
                    italic: style.is_some_and(|s| s.italic),
                    underline: crate::model_view::text_decoration_wire_str(
                        style.map_or(TextDecoration::None, |s| s.underline),
                    ),
                    strike: crate::model_view::text_decoration_wire_str(
                        style.map_or(TextDecoration::None, |s| s.strike),
                    ),
                    color: (run.color.r, run.color.g, run.color.b, run.color.a),
                    typeface: style.and_then(|s| s.typeface.clone()),
                    highlight: style.and_then(|s| s.highlight),
                });
            }

            return Ok(crate::model_view::text_response_json(
                &shape.id.to_hex(),
                &paragraphs,
            ));
        }

        Err(crate::model_view::unknown_object_error(&object_id))
    }
}
