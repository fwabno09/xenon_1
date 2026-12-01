//! `model_view`: the read-only views of the document, the slides and the
//! diagnostics.

use super::view_shape::{
    shape_find_rel_target, SHAPE_SLIDE_LAYOUT_REL_SUFFIX, SHAPE_SLIDE_MASTER_REL_SUFFIX,
    SHAPE_THEME_REL_SUFFIX,
};
use super::{slide_index_range_error, Engine};
use crate::error::XnError;
use crate::theme::{effective_clr_map, read_clr_map, read_color_scheme};
use xenon_model::edit::{read_notes_text, read_slide_transition};
use xenon_model::lift::lift_part;
use xenon_model::object_id::ObjectId;

impl Engine {
    /// API-REQ-4/5's `model_view`: this run answers six of the seven
    /// named query kinds — the read-only `"meta"` kind ("versions, slide
    /// size", spec07.tex's own wording), `"document"` (App L C.6.2's
    /// "counts, sizes, part inventory summary"; see
    /// [`crate::model_view::document_response_json`]'s own doc comment for
    /// exactly how that prose maps to real fields, and what it deliberately
    /// omits), `"slide"` (App L C.6.2's "shape tree with ObjectIds,
    /// resolved bounds if layout has run, authored properties"; see
    /// [`crate::model_view::slide_response_json`]'s own doc comment for the
    /// same reading, including why "resolved bounds" is always absent in
    /// this slice), `"shape"` (App L C.6.2's own per-shape field set; see
    /// [`Engine::model_view_shape`]'s own doc comment), `"text"` (App L
    /// C.6.2's own worked example: "paragraphs/runs with resolved props +
    /// provenance and per-run source keys"; see
    /// [`Engine::model_view_text`]'s own doc comment for exactly which
    /// fields this slice answers and the one field — font-substitution
    /// provenance — it honestly omits), and `"diagnostics"` (App L C.6.2's
    /// "filter by class/severity/slide (last verify's list)"; see
    /// [`Engine::model_view_diagnostics`]'s own doc comment for the filter
    /// semantics and the documented empty-before-`verify` behavior).
    /// `query_json`'s grammar and `"fonts"`'s own handling (parsed but
    /// reported as recognized-not-yet-implemented, vs. a truly unknown
    /// kind string) both live in [`crate::model_view`] — see that module's
    /// own doc comment for the full reasoning. `&mut self` matches the Rust
    /// surface listing's signature exactly even though no handler in this
    /// slice needs mutable access — `"text"` resolves every field from the
    /// already-lifted model tree, never triggering layout even though App
    /// L C.6.2's own Notes reserve that as `"text"`'s one documented lazy
    /// trigger for a `resolved:true` option this slice does not parse or
    /// implement (a narrower, disclosed scope — see
    /// [`Engine::model_view_text`]'s own doc comment).
    ///
    /// # Errors
    /// `E_QUERY` when `query_json` fails to parse, names no `"kind"`
    /// field, names a kind outside API-REQ-4/5's six-kind grammar, names a
    /// real kind this slice does not yet answer, or (for `"diagnostics"`)
    /// names a filter field with the wrong JSON type or an unrecognized
    /// `class`/`min_severity` value. `"document"` shares that same
    /// `E_QUERY` case for one field now too: a present-but-malformed
    /// `"offset"`/`"limit"` (see [`Engine::model_view_document`]'s own
    /// doc comment) — it has no kind-specific filters of its own, so
    /// pagination is the only new way this kind can fail.
    pub fn model_view(&mut self, query_json: &str) -> Result<String, XnError> {
        let kind = crate::model_view::parse_query_kind(query_json)?;
        match kind.as_str() {
            "meta" => Ok(self.model_view_meta()),
            "document" => self.model_view_document(query_json),
            "slide" => self.model_view_slide(query_json),
            "diagnostics" => self.model_view_diagnostics(query_json),
            "shape" => self.model_view_shape(query_json),
            "text" => self.model_view_text(query_json),
            other if crate::model_view::SUPPORTED_KINDS.contains(&other) => {
                Err(crate::model_view::not_yet_implemented_error(other))
            }
            other => Err(crate::model_view::unknown_kind_error(other)),
        }
    }

    /// The `"meta"` query kind's response body: `modelview_version` (every
    /// `model_view` response carries one, API-REQ-4/5), the kind echoed
    /// back, the real slide count ([`Engine::slide_count`]), and the real
    /// slide size in EMU ([`Engine::slide_size_emu`]) — **both** obtained by
    /// calling the public `Engine` method rather than re-deriving them here,
    /// so a caller that reads `slide_size_emu()` directly and a caller that
    /// reads it out of this `"meta"` payload can never be told two different
    /// numbers. (Until this run the size *was* re-derived inline, which was
    /// a real, if latent, divergence risk: the fallback default in the two
    /// places had to be kept in sync by hand.) Field order and shape are
    /// pinned exactly by this module's own tests (no JSON library exists in
    /// this workspace to guarantee a stable key order for us, so the
    /// guarantee has to be a test, same posture
    /// `crate::error::XnError::record`'s own field-order test already
    /// established).
    ///
    /// Like [`Engine::slide_count`], the `p:sldSz` read runs under
    /// [`Engine::xml_limits`] rather than a fresh default set (API-REQ-19).
    fn model_view_meta(&self) -> String {
        let (cx, cy) = self.slide_size_emu();
        let slide_count = self.slide_count();
        // `crate::model_view::MODELVIEW_VERSION`, not a sixth independent
        // `"0.1"` literal -- see that constant's own doc comment (SPEC-18
        // REL-REQ-8) for why every `modelview_version`-carrying response
        // (this one included) shares one source.
        let modelview_version = crate::model_view::MODELVIEW_VERSION;
        format!(
            "{{\"modelview_version\":\"{modelview_version}\",\"kind\":\"meta\",\"slide_count\":{slide_count},\
             \"slide_size_emu\":{{\"cx\":{cx},\"cy\":{cy}}}}}"
        )
    }

    /// The `"document"` query kind's response body (App L C.6.2). Assembly
    /// itself — the exact field set, what "counts"/"sizes"/"part inventory
    /// summary" map to, and what is deliberately left out — lives in
    /// [`crate::model_view::document_response_json`]'s own doc comment;
    /// this method's job is only to hand that function the real inputs it
    /// needs, each obtained the same way `"meta"` already does:
    /// `self.package` directly (the same `Package` [`Engine::slide_count`]/
    /// [`Engine::verify`]/[`Engine::compile_timeline`] all read), and
    /// `self.slide_count()`/`self.slide_size_emu()` — the public `Engine`
    /// methods, never re-derived here — so a caller reading either directly
    /// and a caller reading them out of this `"document"` payload can never
    /// be told two different numbers (the identical non-divergence argument
    /// [`Engine::model_view_meta`]'s own doc comment already makes for the
    /// same pair of values).
    ///
    /// **Now takes `query_json` and returns `Result`** (it used to ignore
    /// the envelope entirely and return a bare `String`): App L C.14's
    /// poll-point map classifies `model_view`'s kinds as "per page item
    /// batch (list kinds), single check (scalar kinds)", and this kind's
    /// `parts` inventory is a list-kind item batch, so `"document"` now
    /// honors the shared `offset`/`limit` pagination envelope exactly as
    /// [`Engine::model_view_diagnostics`] already does — parsed by the
    /// same [`crate::model_view::parse_list_pagination`] that kind's own
    /// filters now use too, so the two list kinds cannot drift on what a
    /// well-formed `offset`/`limit` is. Unrelated envelope fields stay
    /// silently ignored (API-REQ-28), unchanged from before this run.
    ///
    /// # Errors
    /// `E_QUERY` when a present `"offset"`/`"limit"` field is not a
    /// non-negative integer — the same caller-mistake posture
    /// `"diagnostics"`'s identical two fields already have (a malformed
    /// pagination value is reported, never silently ignored or clamped
    /// into range). A well-formed `offset` past the end of the real
    /// inventory is *not* an error: [`crate::model_view::
    /// document_response_json`] answers an empty page instead, per the
    /// shared clamp semantics.
    fn model_view_document(&self, query_json: &str) -> Result<String, XnError> {
        let pagination = crate::model_view::parse_list_pagination(query_json)?;
        Ok(crate::model_view::document_response_json(
            &self.package,
            self.slide_count(),
            self.slide_size_emu(),
            pagination,
        ))
    }

    /// The `"slide"` query kind's response body (App L C.6.2). Assembly —
    /// the exact field mapping from the spec's three-clause prose, and what
    /// is deliberately left out and why — lives in
    /// [`crate::model_view::slide_response_json`]'s own doc comment; this
    /// method's job is gathering the real inputs that function needs, each
    /// obtained the way an existing `Engine` method already obtains it, not
    /// re-derived:
    /// - the requested index, parsed and range-checked by
    ///   [`crate::model_view::parse_slide_index`] (`E_QUERY`) then this
    ///   method (`E_RANGE`);
    /// - the slide's own part name, from
    ///   [`Engine::ordered_slide_part_names`] — the identical list
    ///   [`Engine::slide_count`]/[`Engine::thumbnail_png`]/
    ///   [`Engine::compile_timeline`] already index against, so a
    ///   `"slide"` response and `Engine::slide_count()` can never silently
    ///   disagree about which real slide index N names;
    /// - its resolved layout reference, via
    ///   [`crate::presentation::typed_slide_order`] (already-public,
    ///   already-tested; not a second, independently-written rel-graph
    ///   walk);
    /// - its shape tree, lifted the exact way
    ///   [`Engine::resolve_shape_target`] already lifts every slide part to
    ///   search it (`xenon_model::lift::lift_part`, under
    ///   [`Engine::xml_limits`] — API-REQ-19, the same ceilings this engine
    ///   was opened with, not a fresh default set);
    /// - the deck's own size, via [`Engine::slide_size_emu`] itself, not a
    ///   re-derived pair — see
    ///   [`crate::model_view::slide_response_json`]'s own doc comment for
    ///   why a deck-wide fact is still worth restating on a per-slide
    ///   response.
    ///
    /// A slide part that is missing from the package, fails to re-parse, or
    /// lifts to no `p:cSld/p:spTree` at all is **not** an error here — the
    /// same "malformed optional parts never fail an operation" posture
    /// [`Engine::compile_timeline`]'s own doc comment already states for
    /// the identical situation, and App L C.6.2's own error list for
    /// `model_view` (`E_QUERY`, `E_UNKNOWN_OBJECT`, `E_RANGE`) has no
    /// `E_MALFORMED_REQUIRED` column to report it through. The response is
    /// emitted with an empty `"shapes"` array and a `null` `"layout_ref"`
    /// instead, exactly as a real, structurally-empty slide would answer.
    ///
    /// # Errors
    /// [`crate::model_view::parse_slide_index`]'s own `E_QUERY` cases (a
    /// missing, non-integer, or negative `"index"` field), or `E_RANGE`
    /// (with `details.slide_count`, [`slide_index_range_error`]) when
    /// `index` is a well-formed non-negative integer but outside the deck —
    /// including every index on a deck with no slide-typed parts at all.
    fn model_view_slide(&self, query_json: &str) -> Result<String, XnError> {
        let index = crate::model_view::parse_slide_index(query_json)?;
        let names = self.ordered_slide_part_names();
        let idx = usize::try_from(index).unwrap_or(usize::MAX);
        let part_name = names
            .get(idx)
            .ok_or_else(|| slide_index_range_error("model_view", index, names.len()))?;

        let object_id = ObjectId::derive_part(part_name);
        let layout_ref = crate::presentation::typed_slide_order(&self.package, &self.xml_limits)
            .and_then(|slides| slides.into_iter().find(|s| &s.part_name == part_name))
            .and_then(|s| s.layout_ref);

        let tree = self
            .package
            .part(part_name)
            .and_then(|part| part.xml(&self.xml_limits).ok());
        let shapes = tree
            .and_then(|tree| {
                let mut diags = Vec::new();
                lift_part(tree, part_name, &mut diags).ok().flatten()
            })
            .map(|lifted| lifted.tree.shapes)
            .unwrap_or_default();

        // Read straight off the root and its `p:cSld`, the same two
        // elements `set_slide_hidden`/`set_slide_name` write, so what
        // this reports is exactly what those ops left.
        let (name, hidden) = tree.map_or((None, false), Self::slide_identity_of);
        let identity = crate::model_view::SlideIdentity {
            name: name.as_deref(),
            hidden,
        };
        // Read by the same function the transition ops write through, so
        // the view and the ops share one vocabulary.
        let transition = tree.and_then(read_slide_transition);
        // The notes page this slide relates, read the way `set_slide_notes`
        // writes it.
        let notes = shape_find_rel_target(&self.package, part_name, "/notesSlide")
            .and_then(|n| self.package.part(&n))
            .and_then(|p| p.xml(&self.xml_limits).ok())
            .and_then(read_notes_text);

        // What the slide is painted on, through the chain the renderer
        // resolves it through.
        let background = tree.map_or(crate::model_view::SlideBackgroundView::WHITE, |slide_raw| {
            self.slide_background_view(part_name, slide_raw)
        });

        Ok(crate::model_view::slide_response_json(
            index,
            &object_id.to_hex(),
            part_name,
            self.slide_size_emu(),
            identity,
            transition.as_ref(),
            notes.as_deref(),
            background,
            layout_ref.as_ref(),
            &shapes,
        ))
    }

    /// A slide's background as the `"slide"` view reports it, resolved by
    /// the very functions the renderer paints it with -- slide, then
    /// layout, then master -- and in the renderer's own order of
    /// precedence: a picture covers a gradient, which covers a solid
    /// colour. So the view and the picture cannot disagree about what is
    /// behind a slide's shapes.
    fn slide_background_view(
        &self,
        part_name: &str,
        slide_raw: &xenon_xml::rawtree::RawTree,
    ) -> crate::model_view::SlideBackgroundView {
        let layout_name =
            shape_find_rel_target(&self.package, part_name, SHAPE_SLIDE_LAYOUT_REL_SUFFIX);
        let master_name = layout_name
            .as_deref()
            .and_then(|ln| shape_find_rel_target(&self.package, ln, SHAPE_SLIDE_MASTER_REL_SUFFIX));
        let theme_name = master_name
            .as_deref()
            .and_then(|m| shape_find_rel_target(&self.package, m, SHAPE_THEME_REL_SUFFIX));
        let layout_raw = layout_name
            .as_deref()
            .and_then(|n| self.package.part(n))
            .and_then(|p| p.xml(&self.xml_limits).ok());
        let master_raw = master_name
            .as_deref()
            .and_then(|n| self.package.part(n))
            .and_then(|p| p.xml(&self.xml_limits).ok());
        let theme_raw = theme_name
            .as_deref()
            .and_then(|n| self.package.part(n))
            .and_then(|p| p.xml(&self.xml_limits).ok());
        let master_map = master_raw.and_then(read_clr_map).unwrap_or_default();
        let clr_map = effective_clr_map(Some(slide_raw), &master_map);
        let scheme = theme_raw.and_then(read_color_scheme).unwrap_or_default();

        let picture = crate::image::resolve_slide_background_image(
            slide_raw,
            part_name,
            layout_raw,
            layout_name.as_deref(),
            master_raw,
            master_name.as_deref(),
            theme_raw,
            theme_name.as_deref(),
            &self.package,
            &clr_map,
            &scheme,
        );
        if picture.is_some() {
            return crate::model_view::SlideBackgroundView {
                kind: "picture",
                srgb: None,
            };
        }
        if let Some(gradient) = crate::theme::resolve_slide_background_gradient(
            slide_raw, layout_raw, master_raw, &clr_map, &scheme,
        ) {
            // One colour to stand for all of it: the mean of its stops.
            let n = u32::try_from(gradient.stops.len()).unwrap_or(0).max(1);
            let sum = gradient.stops.iter().fold((0u32, 0u32, 0u32), |acc, stop| {
                (
                    acc.0 + u32::from(stop.color.r),
                    acc.1 + u32::from(stop.color.g),
                    acc.2 + u32::from(stop.color.b),
                )
            });
            let mean = |total: u32| u8::try_from(total / n).unwrap_or(u8::MAX);
            return crate::model_view::SlideBackgroundView {
                kind: "gradient",
                srgb: Some((mean(sum.0), mean(sum.1), mean(sum.2))),
            };
        }
        let solid = crate::theme::resolve_slide_background(
            slide_raw, layout_raw, master_raw, theme_raw, &clr_map, &scheme,
        );
        crate::model_view::SlideBackgroundView {
            kind: "solid",
            srgb: Some((solid.r, solid.g, solid.b)),
        }
    }

    /// A slide part's own `(p:cSld@name, hidden)`, read off its tree.
    ///
    /// Attribute values come back unescaped; anything malformed reads as
    /// "no name" and "shown" rather than failing the whole query, because
    /// a model view that refused to describe a slide over an unreadable
    /// label would be the wrong trade.
    fn slide_identity_of(tree: &xenon_xml::rawtree::RawTree) -> (Option<String>, bool) {
        use xenon_xml::rawtree::RawKind;
        let attr = |node: usize, want: &[u8]| -> Option<String> {
            match &tree.node(node).kind {
                RawKind::Element { attrs, .. } => attrs
                    .iter()
                    .find(|a| a.name.as_slice() == want)
                    .and_then(|a| xenon_xml::text::attr_value(&a.value_raw).ok()),
                _ => None,
            }
        };
        let root = tree.root_index();
        let hidden = matches!(attr(root, b"show").as_deref(), Some("0" | "false"));
        let name = match &tree.node(root).kind {
            RawKind::Element { children, .. } => children
                .iter()
                .copied()
                .find(|&c| match &tree.node(c).kind {
                    RawKind::Element { name, .. } => {
                        name.as_slice() == b"cSld" || name.ends_with(b":cSld")
                    }
                    _ => false,
                })
                .and_then(|c_sld| attr(c_sld, b"name")),
            _ => None,
        };
        (name, hidden)
    }

    /// The `"diagnostics"` query kind's response body (App L C.6.2:
    /// `diagnostics{slide?, class?, min_severity?}`, filtering "last
    /// verify's list"). Filters and pagination are parsed by
    /// [`crate::model_view::parse_diagnostics_filter`]; the filtered,
    /// paginated slice is then handed to
    /// [`crate::model_view::diagnostics_response_json`] for serialization —
    /// the same input-gathering/output-formatting split
    /// [`Engine::model_view_document`] already uses.
    ///
    /// **Filtering is applied to [`Engine::last_report`]'s diagnostics —
    /// this method never runs verification itself.** App L C.6.2's own
    /// `model_view` notes: "Responses are assembled from the model +
    /// sidecars only"; a report is exactly such a sidecar, produced by a
    /// prior [`Engine::verify`] call, not something `model_view` computes
    /// on demand.
    ///
    /// **Documented choice: `verify` never called on this handle.**
    /// [`Engine::last_report`] is `None` until the first successful
    /// `verify`. Rather than treating that as an error (there is no
    /// obviously-correct `E_*` catalog code for "you haven't called a
    /// different method yet", and App L C.6.2 lists none for this kind),
    /// this returns the same shape a real, empty result set would:
    /// `items:[]`, `total:0`. A caller that never verified sees an *empty*
    /// diagnostics list, not a report describing a clean document — those
    /// are different claims, and the empty-list one is the honest one to
    /// make from data that was simply never computed.
    ///
    /// **Pagination.** `offset` defaults to `0` and is clamped to `total`
    /// (an `offset` past the end returns an empty page, not an error, the
    /// same "page past the end" tolerance most list APIs give). `limit`,
    /// when the caller supplies one, caps the returned page and is echoed
    /// back verbatim in the response's own `"limit"` field. When the
    /// caller supplies none, spec07.tex names no default page size for
    /// this surface (contrast [`Engine::thumbnail_png`]'s `max_edge`,
    /// which SPEC-05 RN-REQ-8 pins at 256), and
    /// [`xenon_verify::report::MAX_DIAGNOSTICS_TOTAL`] (50,000) already
    /// bounds how large a retained [`Engine::last_report`] can ever be —
    /// so the documented choice here is "no limit" means every matching
    /// record past `offset` is returned in one page, and the response's
    /// own `"limit"` field then echoes the count actually returned (never
    /// a sentinel or `null`), which keeps every response the same shape
    /// (`limit` a plain JSON integer) whether or not the caller named one.
    fn model_view_diagnostics(&self, query_json: &str) -> Result<String, XnError> {
        let filter = crate::model_view::parse_diagnostics_filter(query_json)?;
        let all: &[xenon_verify::diagnostic::Diagnostic] = self
            .last_report
            .as_ref()
            .map_or(&[], |report| report.diagnostics.as_slice());
        let matched: Vec<&xenon_verify::diagnostic::Diagnostic> = all
            .iter()
            .filter(|d| filter.slide.map_or(true, |slide| d.slide == slide))
            .filter(|d| filter.class.map_or(true, |class| d.class == class))
            .filter(|d| filter.min_severity.map_or(true, |min| d.severity <= min))
            .collect();
        let total = matched.len();
        let offset = filter.offset.min(total);
        let page: Vec<&xenon_verify::diagnostic::Diagnostic> = match filter.limit {
            Some(limit) => matched[offset..].iter().copied().take(limit).collect(),
            None => matched[offset..].to_vec(),
        };
        let effective_limit = filter.limit.unwrap_or(page.len());
        Ok(crate::model_view::diagnostics_response_json(
            &page,
            total,
            offset,
            effective_limit,
        ))
    }
}
