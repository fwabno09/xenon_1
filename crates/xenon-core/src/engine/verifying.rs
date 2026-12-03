//! Verifying the document and compiling its timeline.

use super::Engine;
use crate::error::{XnCode, XnError};
use crate::render::slide_part_names;
use xenon_model::rels::RelEdge;
use xenon_xml::guard::XmlLimits;

impl Engine {
    /// App. L C.2's frozen `verify(opts_json) -> report_json`: run this
    /// crate's real detector set over the document this `Engine` already
    /// holds open and return SPEC-06's Report as canonical JSON
    /// ([`xenon_verify::report::Report::to_json_string`]). The work itself
    /// is [`crate::verify::verify_package_cancellable`] (the `checks`-aware
    /// sibling [`crate::verify::verify_package`] wraps unconditionally, and
    /// which [`crate::verify::verify_document`] also reaches through that
    /// wrapper) — the same `Package`, in the same presentation order.
    /// Nothing is re-opened and nothing is mutated (App. L C.6.4: "Never
    /// mutates").
    ///
    /// **What this actually checks, stated plainly.** SPEC-06's diagnostic
    /// class registry is nine classes wide (`overflow`, `collision`,
    /// `off-slide`, `contrast`, `reading-order`, `broken-reference`,
    /// `font-substitution`, `unsupported-script`, `unsupported-feature`).
    /// `crate::verify` implements eight of the nine today; only `overflow`
    /// has no detector at all *among that nine* (`font-substitution`
    /// joined the implemented seven this round — see
    /// `crate::verify::detect_font_substitution`'s own doc comment for its
    /// exact scope), and all three oracle sections still report `not_run`
    /// rather than any fabricated `ran` result. `crate::verify`'s own
    /// taxonomy is thirteen classes wide, not nine — Appendix E adds four
    /// more (`invalid-value`, `placeholder-orphan`, `duplicate-id`,
    /// `autofit-mismatch`); `autofit-mismatch` also has no detector, for
    /// the identical reason `overflow` doesn't (`crate::verify::
    /// UNIMPLEMENTED_CLASSES`'s own doc comment). Both unimplemented
    /// classes are named in the returned report's own `skipped_detectors[]`
    /// (a `"<class>:not_implemented"` entry each, *every* call, `checks`
    /// or not) — App. L C.6.4's own note ("absence-of-finding vs
    /// absence-of-looking must be distinguishable downstream") is honored
    /// structurally now rather than left as a known gap; a consumer
    /// reading a clean report from this method can tell "looked and found
    /// nothing" from "no detector exists" for every one of the thirteen
    /// classes, not just eleven of them.
    ///
    /// **`opts_json`'s `checks` field is now honored** — meaningless
    /// against the one-detector set this method used to wrap, meaningful
    /// against seven. App. L C.6.4's `VerifyOptions` are `{raster?,
    /// reference?, tolerances_version?, checks?}`. `raster` and
    /// `reference` still are not honored: no perceptual or
    /// geometry-vs-reference oracle exists to switch on, so those two
    /// sections stay the unconditional `not_run` C.6.4's own
    /// partial-report rule prescribes for exactly that case — honest
    /// about capability rather than silently reporting a comparison never
    /// run. `tolerances_version` likewise has no registry to pin against
    /// yet. `checks`, by contrast, is parsed and validated here
    /// (`crate::verify`'s own `parse_checks_filter`, called before
    /// dispatch) and then honored for real:
    /// [`crate::verify::verify_package_cancellable`] runs only the named
    /// classes, gating each detector's own call site independently rather
    /// than discarding findings after the fact. Every class this call
    /// does not run — because `checks` excluded it, or because no
    /// detector exists for it — is named in the returned report's
    /// `skipped_detectors[]`, tagged `"<class>:filtered"` or
    /// `"<class>:not_implemented"` respectively, so the two absences
    /// stay distinguishable downstream exactly as C.6.4 requires. An
    /// unrecognized class name inside `checks` is a caller mistake, not a
    /// silently-empty filter: this method surfaces `E_INVALID_ARG` naming
    /// every recognized class, matching App. L C.6.4's own Errors line
    /// verbatim ("`E_INVALID_ARG` (unknown check names — listed)"). The
    /// remaining unread fields (`raster`, `reference`,
    /// `tolerances_version`) still fall under API-REQ-28's "Unknown JSON
    /// option fields are ignored" rule; the envelope's *shape* is still
    /// checked pre-dispatch regardless (SPEC-07 Security: "every argument
    /// validated pre-dispatch"), so a caller who passes something that is
    /// not an options object at all learns that immediately instead of
    /// having it silently swallowed. This is deliberately stricter than
    /// [`Engine::open`], which ignores its own `opts_json` without even a
    /// shape check; that asymmetry is `open`'s gap, and tightening `open`
    /// is not this method's ticket.
    ///
    /// `&mut self` matches the Rust surface listing's frozen signature
    /// exactly even though nothing here mutates — App. L C.6.4's
    /// implementation note has `verify` share `render`'s per-slide layout
    /// cache, and no such cache exists in this `Engine` yet, so today the
    /// method only ever reads. Same posture as
    /// [`Engine::model_view`]'s own `&mut self`.
    ///
    /// **This run**: a successful call also retains the computed
    /// [`xenon_verify::report::Report`] on `self` (the [`Engine::
    /// last_report`] field), so [`Engine::model_view`]'s `"diagnostics"`
    /// query kind (App L C.6.2: "last verify's list") has real data to
    /// filter. A failed call (`E_INVALID_ARG`, `E_CANCELLED`) leaves
    /// whatever was retained from an earlier successful call untouched.
    ///
    /// # Errors
    /// `E_INVALID_ARG` when `opts_json` is not exactly one well-formed
    /// JSON object, or when its `checks` field (if present) is not an
    /// array of strings, or names an unrecognized class — the message
    /// lists every recognized [`xenon_verify::diagnostic::DiagnosticClass`]
    /// wire spelling, matching App. L C.6.4's own Errors line ("unknown
    /// check names — listed"). Every fatal class verify could otherwise
    /// hit (`E_NOT_OPC`, `E_ENCRYPTED`, `E_MALFORMED_REQUIRED`) was already
    /// discharged by [`Engine::open`] before this `Engine` existed, and
    /// problems found *in* the document are diagnostics rather than errors
    /// by construction (API-REQ-16, restated by C.6.4: "content problems
    /// are never errors here"). C.6.4 also names `E_RESOURCE` and
    /// `E_CANCELLED`; `E_RESOURCE` is not reachable here (no per-operation
    /// resource accounting exists yet), but `E_CANCELLED` now is —
    /// [`crate::verify::verify_package_cancellable`]'s per-slide poll point
    /// (`"verify.slide_boundary"`) is given this `Engine`'s own
    /// [`Engine::cancel_handle`] token, snapshotted fresh at entry, so a
    /// [`Engine::cancel_handle`] clone's `cancel()` observed between two
    /// slide boundaries stops this call there and surfaces the catalog's
    /// `E_CANCELLED` (code 5) with the real epoch pair in `details`.
    pub fn verify(&mut self, opts_json: &str) -> Result<String, XnError> {
        crate::model_view::validate_options_object(opts_json).map_err(|reason| {
            XnError::new(
                XnCode::InvalidArg,
                "verify",
                format!("malformed verify opts_json: {reason}"),
            )
        })?;
        let checks = crate::verify::parse_checks_filter(opts_json)
            .map_err(|reason| XnError::new(XnCode::InvalidArg, "verify", reason))?;
        let xml_limits = XmlLimits::default();
        let token = self.cancel_handle().token();
        // The report names the document it is about by fingerprint. After
        // an edit the package was reopened without one (`Package::reopen`
        // leaves it to whoever first wants it), and this is who wants it.
        self.package.fingerprint(&self.current);
        let report = crate::verify::verify_package_cancellable(
            &self.package,
            &xml_limits,
            &token,
            checks.as_deref(),
        )?;
        let json = report.to_json_string();
        // Retained for `model_view`'s `"diagnostics"` query kind (see
        // `last_report`'s own doc comment) — computed from `report` after
        // `to_json_string()` has already consumed it by shared reference,
        // so this is a move, not a clone: the JSON string returned to the
        // caller and the `Report` retained on `self` are never two
        // separately-produced copies that could drift apart.
        self.last_report = Some(report);
        Ok(json)
    }

    /// API-REQ-18 / App L C.2's `compile_timeline`: parse this slide's
    /// `p:transition` (plain or in PowerPoint's `mc:AlternateContent`
    /// form) and `p:timing` block through `xenon-anim` and return the
    /// Timeline IR JSON document ([`crate::timeline::timeline_ir_json`]).
    ///
    /// **`slide` is 0-based** — App L C.6's boundary-JSON rule ("indexes
    /// 0-based"), restated in spec07.tex's own API-REQ-4/5 paragraph as
    /// "indexes are 0-based everywhere (frozen)". Note this is the
    /// *opposite* base from `crate::render::render_slide_by_index`'s
    /// `slide_index_1based`, which implements SPEC-11's CLI-facing
    /// `--slide N` grammar; the two conventions genuinely differ (CLI vs.
    /// API boundary), so they are named for their base rather than
    /// silently reconciled. Indexes address slides in true presentation
    /// order (`p:sldIdLst` resolved through the rel graph), the same
    /// two-step composition [`Engine::slide_count`] uses and for the same
    /// reason — falling back to [`slide_part_names`]'s lexicographic
    /// stopgap only when the presentation part will not resolve.
    ///
    /// Compilation itself never fails: spec08.tex's own error-handling
    /// section says "problems are diagnostics", so an unresolvable
    /// animation target, an unmapped timing element, or a clamped clock
    /// value all appear in the returned document's `diagnostics` array
    /// with the node still present, not as an `Err`.
    ///
    /// **Not implemented here, stated rather than implied**: App L C.2
    /// also says the result is "cached per slide; invalidated by mutation
    /// of that slide". There is no cache — every call recompiles — and
    /// there is nothing yet to invalidate against, because `Engine` has no
    /// mutation surface at all (`apply_transaction` is unimplemented) and
    /// no interior mutability to hold a cache in. `&mut self` matches the
    /// Rust surface listing's signature exactly so the cache can land
    /// later without an API break, the same reason
    /// [`Engine::model_view`]'s `&mut self` is already wider than its
    /// current body needs.
    ///
    /// # Errors
    /// `E_RANGE` when `slide` is not a valid 0-based index into the
    /// deck, or when the deck has no slide-typed parts at all. App D's
    /// operation × error matrix marks exactly 4/5/6/12/14/99 as reachable
    /// for `compile_timeline`; of those, only 6 (`E_RANGE`) has a real
    /// path in this slice — 5 (`E_CANCELLED`) needs this method to take
    /// and poll a [`crate::cancel::CancelToken`], which it does not do
    /// (the epoch itself exists on this `Engine` now, per
    /// [`Engine::cancel_handle`]; this method simply never checks it), 12
    /// needs handle-lifecycle machinery this crate still does not have,
    /// and 4/99 would come from limits/panic plumbing this method does
    /// not add. A slide part
    /// whose XML will not re-parse, or that carries no `p:spTree`, is
    /// deliberately **not** an error here either: it yields an empty
    /// timeline plus an `invalid-structure` diagnostic, because App D's
    /// matrix gives `compile_timeline` no `E_MALFORMED_REQUIRED` (3)
    /// column and slide parts are not in `open`'s fatal set.
    pub fn compile_timeline(&mut self, slide: u32) -> Result<String, XnError> {
        let xml_limits = XmlLimits::default();
        let names = crate::presentation::slide_order(&self.package, &xml_limits)
            .unwrap_or_else(|| slide_part_names(&self.package));
        let part_name = names
            .get(slide as usize)
            .ok_or_else(|| {
                XnError::with_details(
                    XnCode::Range,
                    "api.validate",
                    format!("slide {slide} out of range (0-based)"),
                    &format!("{{\"slide_count\":{}}}", names.len()),
                )
            })?
            .clone();

        let mut diags: Vec<xenon_anim::diag::Diagnostic> = Vec::new();
        let lifted = self.lift_slide_for_timeline(&part_name, &xml_limits, &mut diags);
        // `p:transition` before `p:timing`: CT_Slide's own order, so the
        // diagnostics stay in document order.
        let transition = lifted.as_ref().and_then(|l| {
            xenon_anim::transition::compile_transition(&l.root_unknown, &xml_limits, &mut diags)
        });
        let flat = lifted
            .as_ref()
            .and_then(|l| self.compile_slide_timing(l, &part_name, &xml_limits, &mut diags));
        let (root, span_end, media_deps, requires_media_runtime) = match &flat {
            Some((node, span_end, media_deps, requires_media_runtime)) => (
                Some(node),
                *span_end,
                media_deps.as_slice(),
                *requires_media_runtime,
            ),
            None => (None, None, [].as_slice(), false),
        };
        Ok(crate::timeline::timeline_ir_json(
            slide,
            &part_name,
            transition.as_ref(),
            root,
            span_end,
            media_deps,
            requires_media_runtime,
            &diags,
        ))
    }

    /// `compile_timeline`'s first step: the slide part, lifted, or `None`
    /// for one of three genuinely different reasons -- the part is missing
    /// from the package, its XML will not re-parse, or it lifts to no
    /// shape tree at all. All three are anomalies and push an
    /// `invalid-structure` diagnostic rather than failing the call (see
    /// [`Engine::compile_timeline`]'s own `# Errors` note for why an `Err`
    /// is not available here); the IR then has neither a transition nor
    /// nodes.
    fn lift_slide_for_timeline(
        &self,
        part_name: &str,
        xml_limits: &XmlLimits,
        diags: &mut Vec<xenon_anim::diag::Diagnostic>,
    ) -> Option<xenon_model::tree::LiftedPart> {
        let Some(part) = self.package.part(part_name) else {
            diags.push(xenon_anim::diag::Diagnostic::InvalidStructure {
                detail: format!("slide part {part_name} is named by the presentation but absent"),
            });
            return None;
        };
        let tree = match part.xml(xml_limits) {
            Ok(t) => t,
            Err(e) => {
                diags.push(xenon_anim::diag::Diagnostic::InvalidStructure {
                    detail: format!("slide part {part_name} failed to parse: {e}"),
                });
                return None;
            }
        };
        let mut lift_diags = Vec::new();
        match xenon_model::lift::lift_part(tree, part_name, &mut lift_diags) {
            Ok(Some(l)) => Some(l),
            Ok(None) => {
                diags.push(xenon_anim::diag::Diagnostic::InvalidStructure {
                    detail: format!("slide part {part_name} has no p:cSld/p:spTree to target"),
                });
                None
            }
            Err(e) => {
                diags.push(xenon_anim::diag::Diagnostic::InvalidStructure {
                    detail: format!("slide part {part_name} failed to lift: {e}"),
                });
                None
            }
        }
    }

    /// `compile_timeline`'s timing step, over the part
    /// [`Engine::lift_slide_for_timeline`] lifted: `None`, with no
    /// diagnostic, when the slide authors no `p:timing`.
    ///
    /// The returned tuple's last two fields are [`xenon_anim::media::
    /// collect_media_deps`]'s own return value (`media_deps`,
    /// `requires_media_runtime`) — computed here, alongside `flatten`,
    /// from the identical `root`/`lifted.tree` this function already has
    /// in scope, against `self.package.rel_graph().edges_from(part_name)`
    /// (cloned into owned [`RelEdge`]s: `xenon-anim`'s own ARCH-REQ-1 edge
    /// stops at `xenon-model`, so it takes a plain `&[RelEdge]` rather
    /// than the `Package`-only-constructible `RelGraph` itself — see
    /// `xenon_anim::media`'s own top doc comment for the full reasoning).
    fn compile_slide_timing(
        &self,
        lifted: &xenon_model::tree::LiftedPart,
        part_name: &str,
        xml_limits: &XmlLimits,
        diags: &mut Vec<xenon_anim::diag::Diagnostic>,
    ) -> Option<(
        xenon_anim::flatten::FlatNode,
        Option<u32>,
        Vec<String>,
        bool,
    )> {
        let root = xenon_anim::node::compile_timing(
            &lifted.root_unknown,
            part_name,
            &lifted.tree,
            xml_limits,
            diags,
        )?;
        let (flat, span_end) = xenon_anim::flatten::flatten(&root);
        let rels: Vec<RelEdge> = self
            .package
            .rel_graph()
            .edges_from(part_name)
            .into_iter()
            .cloned()
            .collect();
        let (media_deps, requires_media_runtime) =
            xenon_anim::media::collect_media_deps(&root, &lifted.tree, &rels, xml_limits, diags);
        Some((flat, span_end, media_deps, requires_media_runtime))
    }
}
