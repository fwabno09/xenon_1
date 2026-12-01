//! SPEC-07 §"The read / tool-call API" (API-REQ-4/5): the query-kind
//! grammar for [`crate::engine::Engine::model_view`].
//!
//! **This run's real slice**: a hand-rolled (no `serde_json` — none exists
//! anywhere in this workspace yet, `crate::error`'s own doc comment says
//! the same) recursive-descent parse of the `query_json` envelope, enough
//! to extract the top-level `"kind"` string field per API-REQ-4/5's own
//! grammar ("`model_view` query kinds v0.1: `document`, `slide` {index},
//! `shape` {object_id}, `text` {object_id}, `diagnostics` {filters},
//! `fonts`, and the read-only `meta` kind ... unknown kinds return
//! `E_QUERY` with the supported list in the error detail"), plus the three
//! query kinds [`crate::engine::Engine::model_view`] actually answers as of
//! this run: `meta`, `document` (the latter's response assembled by
//! [`document_response_json`] in this module, from real `Package` data —
//! see that function's own doc comment for the exact field mapping and
//! scope line), and `diagnostics` (filtered/paginated over
//! [`crate::engine::Engine`]'s own retained last [`xenon_verify::report::
//! Report`]; response assembled by [`diagnostics_response_json`], filters
//! parsed and validated by [`parse_diagnostics_filter`] — see both
//! functions' own doc comments). The other four kinds parse fine (this
//! module doesn't care what "index"/"object_id" values, if present,
//! actually are — it only needs the outer `"kind"` field, or for
//! `diagnostics`, the three filter fields plus the shared pagination pair)
//! but `Engine::model_view` itself reports them as a *documented,
//! not-yet-implemented* case, distinct from a truly unrecognized string —
//! see [`not_yet_implemented_error`]'s own doc comment for why both still
//! map to the same `E_QUERY` catalog code.
//!
//! **Deliberately not a general-purpose JSON library.** The scanner this
//! module drives ([`crate::json`]) *does* walk arbitrarily nested
//! objects/arrays/strings/numbers/literals correctly (API-REQ-28's own
//! "Unknown JSON option fields are ignored" forward-compatibility rule
//! means a caller's `{"kind":"slide","index":5,"future":{"nested":[1,2]}}`
//! must not fail just because this slice doesn't understand `index` or
//! `future`), but it never *materializes* a general JSON value type, never
//! parses numbers into a Rust numeric type, and is not `pub` outside this
//! crate — it exists solely to answer one question: "what string, if any,
//! is `query_json`'s top-level `\"kind\"` field?" A real JSON-value model
//! (for `slide`/`shape`/`text`/`diagnostics` query *parameters*, and for
//! the eventual response bodies those kinds would need) is exactly the
//! "hand-rolled JSON responder... for one simple query" scope line this
//! run's task brief drew, on purpose — a second, larger hand-rolled parser
//! is not free of bugs either, and every kind past `meta` still needs one
//! before it can do anything real.
//!
//! **Where the scanner itself now lives** (moved in an earlier run,
//! unchanged in behavior): `skip_ws`/`parse_string`/`skip_value`/
//! `skip_container` and friends were private to this module until
//! [`crate::open_options`] became a second caller that needed the
//! identical primitives to read `Engine::open`'s `opts_json`. They moved
//! verbatim into [`crate::json`] rather than being copied — the same
//! "same crate, same JSON posture, one escaper" reasoning
//! [`crate::error::json_escape_into`] already records for the writing
//! side. Every parser test below still exercises them through
//! [`extract_top_level_kind`](self::query::extract_top_level_kind), which is how the move is known to have
//! been faithful.
//!
//! **Second consumer, this run (`Engine::thumbnail_png`'s `opts_json`).**
//! Every SPEC-07 method takes its arguments as "UTF-8 JSON against
//! published schemas" (API-REQ-6..10's own wording; API-REQ-28's "Unknown
//! JSON option fields are ignored" forward-compatibility rule applies to
//! `opts_json` exactly as it does to `query_json`), so
//! [`crate::engine::Engine::thumbnail_png`] needs the *same* top-level-
//! field lookup out of the *same* envelope grammar — for one integer,
//! `max_edge`, instead of one string, `kind`. That lookup lives here,
//! sharing this module's `skip_ws`/`parse_string`/`skip_value`
//! primitives ([`extract_top_level_raw`](self::query::extract_top_level_raw), which
//! [`extract_top_level_kind`](self::query::extract_top_level_kind) is now itself expressed in terms of), rather
//! than as a second hand-rolled scanner somewhere else: a duplicate
//! `skip_value` is precisely the thing that would drift, and the traps its
//! own tests already pin (a `}` inside a string value, an escaped quote, a
//! nested container) are identical for both callers. The module keeps its
//! `model_view` name because that is still the only *query* surface it
//! serves; the JSON-emission half of the same no-`serde_json` posture
//! already lives one module over, in [`crate::error::json_string`].

mod diagnostics;
mod document;
mod query;
mod shape;
mod slide;
mod text;

#[cfg(test)]
use self::query::extract_top_level_kind;
#[cfg(test)]
use self::shape::{xml_local_element_name, xml_tag_attr_value, ShapeGeometryView};
#[cfg(test)]
use xenon_model::tree::AlignKind;
#[cfg(test)]
use xenon_model::tree::PhRef;
#[cfg(test)]
use xenon_model::tree::Shape;
#[cfg(test)]
use xenon_model::tree::ShapeNode;
#[cfg(test)]
use xenon_raster::backend::TextDecoration;
#[cfg(test)]
use xenon_xml::emit::UnknownBag;

pub(crate) use self::diagnostics::{diagnostics_response_json, parse_diagnostics_filter};
pub(crate) use self::document::document_response_json;
#[cfg(test)]
pub(crate) use self::query::extract_top_level_raw;
pub(crate) use self::query::{
    extract_top_level_integer, not_yet_implemented_error, parse_list_pagination, parse_query_kind,
    unknown_kind_error, validate_options_object,
};
pub(crate) use self::shape::{
    find_shape_by_id, parse_shape_query, shape_geometry_from_sp_pr_bag, shape_response_json,
    unknown_object_error, ShapeFillView, ShapeSearchResult, ShapeXfrmView,
};
pub(crate) use self::slide::{
    parse_slide_index, slide_response_json, SlideBackgroundView, SlideIdentity,
};
pub(crate) use self::text::{
    align_kind_wire_str, parse_text_query, text_decoration_wire_str, text_response_json,
    TextBulletView, TextParagraphView, TextRunView,
};

/// API-REQ-4/5's own six-kinds-plus-`meta` list, spec order (the spec
/// text's own enumeration order: "`document`, `slide` ..., `shape` ...,
/// `text` ..., `diagnostics` ..., `fonts`, and the read-only `meta` kind").
/// Used both to build the `E_QUERY` detail's `"supported"` array and to
/// distinguish "recognized SPEC-07 kind, not yet implemented" from "not a
/// SPEC-07 kind at all" in [`crate::engine::Engine::model_view`].
pub(crate) const SUPPORTED_KINDS: &[&str] = &[
    "document",
    "slide",
    "shape",
    "text",
    "diagnostics",
    "fonts",
    "meta",
];

/// The `modelview_version` field every `model_view` response envelope
/// carries (API-REQ-4/5), and the exact value SPEC-18's REL-REQ-8
/// (`specs/spec18.tex` line 16: "schema versions (report/ModelView/IR/
/// changeset) evolve per their own rules and are printed by `xenon
/// version`") means by "ModelView". One constant, not five independent
/// literals: [`document_response_json`], [`slide_response_json`],
/// [`diagnostics_response_json`], [`shape_response_json`], and
/// [`text_response_json`] all interpolate this instead of each spelling
/// `"0.1"` on its own — the same "bump one constant, every emitter and
/// every reader of it move together" discipline [`crate::timeline::
/// IR_VERSION`] and [`xenon_verify::report::REPORT_VERSION`] already
/// establish for their own schemas. Bump alongside any ModelView
/// response-shape change.
pub(crate) const MODELVIEW_VERSION: &str = "0.1";

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests;
