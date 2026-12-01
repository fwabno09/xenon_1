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
//! [`extract_top_level_kind`], which is how the move is known to have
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
//! primitives ([`extract_top_level_raw`], which
//! [`extract_top_level_kind`] is now itself expressed in terms of), rather
//! than as a second hand-rolled scanner somewhere else: a duplicate
//! `skip_value` is precisely the thing that would drift, and the traps its
//! own tests already pin (a `}` inside a string value, an escaped quote, a
//! nested container) are identical for both callers. The module keeps its
//! `model_view` name because that is still the only *query* surface it
//! serves; the JSON-emission half of the same no-`serde_json` posture
//! already lives one module over, in [`crate::error::json_string`].

use crate::error::{json_string, XnCode, XnError};
use crate::json::{parse_string, skip_container, skip_value, skip_ws};
use crate::presentation::SlideLayout;
use xenon_model::edit::SlideTransitionView;
use xenon_model::package::Package;
use xenon_model::tree::{AlignKind, PhRef, Shape, ShapeNode};
use xenon_raster::backend::TextDecoration;
use xenon_verify::diagnostic::{Diagnostic, DiagnosticClass, Severity};
use xenon_xml::emit::UnknownBag;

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

/// `{"supported":["document","slide",...]}` — API-REQ-4/5's own required
/// error-detail shape ("unknown kinds return `E_QUERY` with the supported
/// list in the error detail").
fn supported_kinds_detail_json() -> String {
    let items: Vec<String> = SUPPORTED_KINDS.iter().map(|k| json_string(k)).collect();
    format!("{{\"supported\":[{}]}}", items.join(","))
}

/// A caller `query_json` that fails to parse at all, or parses but never
/// names a `"kind"` field — API-REQ-4/5's grammar has no separate code for
/// "malformed request" vs. "unrecognized kind" (the frozen v0.1 catalog,
/// API-REQ-25, has exactly one query-shaped code, `E_QUERY`), so both
/// collapse to the same catalog code with a detail message distinguishing
/// the reason in plain text.
fn query_error(reason: &str) -> XnError {
    XnError::with_details(
        XnCode::Query,
        "model_view",
        format!("malformed model_view query_json: {reason}"),
        &supported_kinds_detail_json(),
    )
}

/// A `"kind"` string that parsed fine but names none of
/// [`SUPPORTED_KINDS`] — API-REQ-4/5's literal "unknown kinds return
/// `E_QUERY` with the supported list in the error detail" case.
pub(crate) fn unknown_kind_error(kind: &str) -> XnError {
    XnError::with_details(
        XnCode::Query,
        "model_view",
        format!("unknown model_view query kind {kind:?}"),
        &supported_kinds_detail_json(),
    )
}

/// A `"kind"` string that *is* one of [`SUPPORTED_KINDS`] per the spec
/// text, but that this `Engine` slice does not yet answer (every kind
/// except `"meta"`, `"document"`, and `"diagnostics"`, as of this run).
/// Honesty over silence:
/// the spec's own six-kind grammar is real and the string was recognized as
/// belonging to it — this is not the same failure as a typo'd or made-up
/// kind string, even though the frozen v0.1 catalog has no separate code to
/// say so (no `E_NOT_IMPLEMENTED` exists, and inventing one would violate
/// API-REQ-25's "frozen at v0.1, additive after" — the catalog's fifteen
/// non-`XN_OK` codes are exactly the fifteen the spec text lists, no more).
/// The detail's `message` field is where the distinction actually lives.
pub(crate) fn not_yet_implemented_error(kind: &str) -> XnError {
    XnError::with_details(
        XnCode::Query,
        "model_view",
        format!(
            "model_view query kind {kind:?} is a recognized SPEC-07 query kind, \
             not yet implemented by this Engine slice"
        ),
        &supported_kinds_detail_json(),
    )
}

// ------------------------------------- list-kind pagination (shared, SPEC-11
// v1.9 `xenon inspect --paginate` / CLI-REQ-8)

/// The `offset`/`limit` pagination pair every list-shaped `model_view`
/// response shares (spec07.tex API-REQ-4/5: "pagination \{offset, limit\}
/// -> \{items, total\} on list-shaped responses" — `offset`/`limit` are
/// siblings of `"kind"` in the query envelope, not nested inside any one
/// kind's own filters, so they are parsed once, the same way, for every
/// list kind, not re-derived per kind). App L C.6.2's own list-kind rule
/// ("list kinds return `{items,total,offset,limit}`") and App L C.14's
/// poll-point map (which classifies `model_view`'s kinds as "per page
/// item batch (list kinds), single check (scalar kinds)") agree on which
/// kinds these are: as of this `Engine` slice, `"diagnostics"` (its
/// `items`) and `"document"` (its `parts`) — see [`parse_diagnostics_filter`]
/// and [`crate::engine::Engine::model_view_document`] for the two real
/// callers of [`parse_list_pagination`] below.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ListPagination {
    /// 0-based start index into the (post-filter, for kinds that filter)
    /// item list; defaults to `0` when absent. Clamping to the real
    /// `total` is each *caller's* job (this struct only parses the raw
    /// field — it never sees the item count needed to clamp), same
    /// division of labor [`DiagnosticsFilter::offset`] already had before
    /// this struct existed.
    pub(crate) offset: usize,
    /// `None` when the caller supplied no `"limit"` at all — distinct
    /// from `Some(0)`, a caller that explicitly asked for zero items (a
    /// valid "just tell me the total" request). See
    /// [`crate::engine::Engine::model_view_diagnostics`]'s own doc
    /// comment for what a response's echoed `"limit"` field reports in
    /// the `None` case.
    pub(crate) limit: Option<usize>,
}

/// Parse the shared [`ListPagination`] envelope fields out of
/// `query_json`. Both fields are optional; a present-but-wrong-shaped
/// field (non-integer, negative) is a caller mistake surfaced as
/// `E_QUERY` — the same "unknown ... params" reading of App L C.6.2's
/// error list [`query_error`]'s own doc comment already gives a
/// malformed/unrecognized field, never a value silently coerced into
/// range (a negative `"offset"`/`"limit"` is reported, not clamped to
/// `0` — clamping only ever applies to a well-formed value that is
/// merely *past the end*, per [`ListPagination::offset`]'s own doc
/// comment).
///
/// Extracted here, verbatim (identical validation, identical two error
/// message strings), from what used to be `parse_diagnostics_filter`'s
/// own inline `offset`/`limit` block, when `"document"` became this
/// parser's second caller — one implementation now, not two hand-kept
/// copies that could silently diverge on what a well-formed `offset`/
/// `limit` is (this codebase's standing "second, driftable copy"
/// concern, e.g. [`extract_top_level_kind`]'s own doc comment states the
/// identical reasoning one layer down, for `"kind"` instead of
/// `offset`/`limit`).
pub(crate) fn parse_list_pagination(query_json: &str) -> Result<ListPagination, XnError> {
    let offset =
        match extract_top_level_integer(query_json, "offset").map_err(|r| query_error(&r))? {
            None => 0,
            Some(n) => usize::try_from(n).map_err(|_| {
                query_error(&format!(
                    "\"offset\" must be a non-negative integer, got {n}"
                ))
            })?,
        };

    let limit = match extract_top_level_integer(query_json, "limit").map_err(|r| query_error(&r))? {
        None => None,
        Some(n) => Some(usize::try_from(n).map_err(|_| {
            query_error(&format!(
                "\"limit\" must be a non-negative integer, got {n}"
            ))
        })?),
    };

    Ok(ListPagination { offset, limit })
}

// ------------------------------------------------------- "document" kind

/// The `"document"` query kind's response body (App L C.6.2: "`document`
/// (counts, sizes, part inventory summary)"), the second of API-REQ-4/5's
/// six named kinds this `Engine` slice answers.
///
/// **Reading "counts, sizes, part inventory summary" against what `"meta"`
/// already owns.** spec07.tex's own API-REQ-4/5 paragraph scopes `"meta"`
/// as "versions, slide size" — so App L C.6.2's fuller "document" prose is
/// read here as the *complementary* facts a document-level overview needs
/// beyond that: `slide_count`/`part_count` (the "counts"), the deck's
/// canvas dimensions plus the package's total part-byte footprint (the
/// "sizes" — the same `slide_size_emu` `"meta"` reports too, since a
/// document overview restating the canvas size alongside slide/part counts
/// is not itself duplicated *work*: it is obtained by calling the same
/// [`crate::engine::Engine::slide_size_emu`] accessor `"meta"` already
/// calls, so the two responses can never disagree), and — the one piece
/// `"meta"` has no field for at all — a real per-part inventory (the "part
/// inventory summary").
///
/// **What this omits, and why (no fabricated placeholder fields):**
/// - **`role`** (SPEC-03's "a part's role comes from the relationship(s)
///   targeting it"): [`xenon_model::package::Package`]'s own `role_of`
///   classifier is a private helper of that module, not exposed to
///   `xenon-core` today. Adding a `role` column would mean widening
///   `xenon-model`'s public surface for this one query kind, which this
///   slice does not do — the field is left out rather than answered with a
///   guess.
/// - **Quarantined members** ([`xenon_model::package::Package::
///   quarantined`] — non-UTF-8 names, `..`/absolute-path/backslash entries
///   SEC-REQ-3 refuses to name as parts at all): excluded from both
///   `part_count` and `parts`. They were never given a part name or a
///   content-type resolution in the first place (`QuarantinedMember` has
///   neither), so folding them into "the part inventory" here would need
///   inventing a name/content-type for something the package layer
///   deliberately never named.
/// - **Original (compressed) ZIP member size**: `Part` retains only the
///   *decompressed* bytes (IO-REQ-6's serialization authority); the
///   on-disk compressed length is not part of `Package`'s retained state
///   anywhere in this workspace, so `parts[].bytes` reports the
///   decompressed length only, named plainly rather than left ambiguous.
/// - **A single document-level "theme reference"**: OOXML themes are
///   authored per slide master (`p:sldMaster` → `a:theme` via its own
///   rels), not once for the whole document; a deck with more than one
///   master can legitimately reference more than one theme part. Picking
///   "the first master's theme" and calling it *the* document theme would
///   misrepresent that multi-master case rather than merely omit a fact,
///   so no `theme` field is included.
///
/// **Pagination (`offset`/`limit`), added when `"document"` became this
/// `Engine` slice's second list kind (App L C.14's poll-point map: "per
/// page item batch (list kinds)" — the `parts` inventory is this kind's
/// item batch).** Mirrors `"diagnostics"`'s own established shape and
/// clamp semantics exactly ([`diagnostics_response_json`]'s own doc
/// comment, and [`crate::engine::Engine::model_view_diagnostics`]'s):
/// `total` is the full inventory length; `offset` is echoed back clamped
/// to `total` (a page past the end is an empty page, not an error);
/// `limit` echoes the caller's own value verbatim when one was supplied,
/// or the page length actually returned when none was (never a sentinel
/// or `null`, so `limit` is always a plain JSON integer). Two deliberate
/// differences from a literal transplant of that shape, both named
/// rather than silent:
///
/// - **The item array keeps its established name `parts`, not
///   `items`.** App L C.6.2's own `"document"` row names the list ("part
///   inventory summary"), the name is pinned by this crate's, the CLI's,
///   and `xenon-wasm`'s existing exact-JSON tests, and renaming it would
///   break every existing consumer for nothing but a more literal
///   reading of the `{items,...}` schema sketch. The pagination
///   *envelope* (`total`/`offset`/`limit`, appended after `parts` in the
///   same order `"diagnostics"` uses) is what a pager actually needs to
///   drive any list kind uniformly — and it is present, unrenamed array
///   or not.
/// - **`part_count` stays, and always equals `total`.** `part_count`
///   predates pagination here and is one of this response's own
///   "counts" facts, describing the *whole package* regardless of
///   pagination — the same "sizes" facts `total_part_bytes` states, only
///   the `parts` array itself is windowed. `"document"` has no filters,
///   so `part_count`/`total` are equal by construction (one loop over
///   `package.parts()` computes both, so they cannot drift); `part_count`
///   is kept so existing consumers keep working unmodified, and `total`
///   is added so a pager can drive *any* list kind off the same three
///   envelope fields without per-kind knowledge. A caller re-assembling
///   the full inventory from every page's `parts`, concatenated, can
///   check the result's length against `part_count`.
///
/// Field order and shape are pinned exactly by this module's and
/// `crate::engine`'s own tests — the same posture
/// [`crate::engine::Engine::model_view`]'s `"meta"` handler already
/// documents (no JSON library in this workspace guarantees a stable key
/// order, so the guarantee has to be a test).
pub(crate) fn document_response_json(
    package: &Package,
    slide_count: u32,
    slide_size_emu: (i64, i64),
    pagination: ListPagination,
) -> String {
    let (cx, cy) = slide_size_emu;
    let parts = package.parts();
    let part_count = parts.len();
    let total = part_count;
    let offset = pagination.offset.min(total);
    let page_len = match pagination.limit {
        Some(limit) => limit.min(total - offset),
        None => total - offset,
    };
    let effective_limit = pagination.limit.unwrap_or(page_len);

    let mut total_part_bytes: u64 = 0;
    let mut parts_json = String::with_capacity(page_len * 32);
    let mut emitted = 0usize;
    for (i, part) in parts.iter().enumerate() {
        // `total_part_bytes`/`part_count` above describe the WHOLE
        // package regardless of pagination (doc comment above), so this
        // loop still walks every part; only the `parts_json` window
        // below is skipped outside `[offset, offset + page_len)`.
        let byte_len = part.bytes().len();
        total_part_bytes += u64::try_from(byte_len).unwrap_or(u64::MAX);
        if i < offset || emitted >= page_len {
            continue;
        }
        if emitted > 0 {
            parts_json.push(',');
        }
        let content_type = package
            .content_types()
            .content_type_of(part.name())
            .content_type();
        parts_json.push_str(&part_inventory_entry_json(
            part.name(),
            content_type,
            byte_len,
        ));
        emitted += 1;
    }
    format!(
        "{{\"modelview_version\":\"{MODELVIEW_VERSION}\",\"kind\":\"document\",\"slide_count\":{slide_count},\
         \"part_count\":{part_count},\"slide_size_emu\":{{\"cx\":{cx},\"cy\":{cy}}},\
         \"total_part_bytes\":{total_part_bytes},\"parts\":[{parts_json}],\
         \"total\":{total},\"offset\":{offset},\"limit\":{effective_limit}}}"
    )
}

/// One entry of the `"document"` query kind's part inventory summary:
/// `{"name":...,"content_type":...,"bytes":...}` — `name` and
/// `content_type` JSON-escaped via the same [`json_string`] escaper every
/// other JSON-emitting site in this crate uses (a part name is caller/
/// author-controlled bytes off a real ZIP archive, not a value this crate
/// invented, so it gets the same escaping discipline as any other untrusted
/// string reaching a JSON response). `content_type` is JSON `null` for
/// [`xenon_model::content_types::CtResolution::Unknown`] (IO-A8: no
/// Override and no matching Default row) — the part is still listed
/// (SPEC-03's own "wild-deck fidelity beats tidiness" posture for
/// unrecognized/junk parts), just without a type to report.
fn part_inventory_entry_json(name: &str, content_type: Option<&str>, bytes: usize) -> String {
    let content_type_json = content_type.map_or_else(|| "null".to_string(), json_string);
    format!(
        "{{\"name\":{},\"content_type\":{content_type_json},\"bytes\":{bytes}}}",
        json_string(name)
    )
}

/// Parse `json` as a top-level JSON object and return the **raw source
/// text** of its field named `key`, if any (`Ok(None)` when the object
/// parses but has no such key at all). Every other field's value is
/// skipped structurally via [`skip_value`], which is what lets both
/// callers tolerate arbitrary fields they do not understand (API-REQ-28's
/// "Unknown JSON option fields are ignored" forward-compatibility rule).
/// The returned slice is the value's own bytes exactly as the caller wrote
/// them (`"meta"` *including* its quotes, `256`, `{"a":1}`), leaving the
/// typed interpretation to the caller — [`extract_top_level_kind`] wants a
/// JSON string, [`extract_top_level_integer`] wants a JSON integer, and
/// neither has to teach this walker about the other's type.
///
/// **Duplicate keys: last one wins** — this project's own standing
/// test-coverage rule calls out "overwriting an already-populated value" as
/// a real, previously-missed bug class, so this function's own loop
/// deliberately *keeps assigning* on every match rather than
/// short-circuiting on the first hit (a `if found.is_none() { … }` guard
/// would silently prefer the *first* key instead and this project has no
/// documented reason to prefer first-over-last for repeated JSON object
/// keys — "last write wins" is the behavior every mainstream JSON decoder
/// this ecosystem's callers are likely to have used already converges on,
/// so it is the least surprising choice here too). **Because the walker
/// now skips every occurrence structurally and only *then* types the
/// surviving one, last-wins holds even when the losing duplicate has a
/// different JSON type** (`{"kind":5,"kind":"meta"}` answers `"meta"`);
/// a previous, `kind`-specialized loop typed each occurrence as it went
/// and so rejected that input outright, contradicting the very rule its own
/// doc comment stated. Any content after the top-level object's closing `}`
/// besides trailing whitespace is an error — being strict here catches
/// caller mistakes (a stray trailing comma, a second top-level value)
/// rather than silently ignoring them.
pub(crate) fn extract_top_level_raw(json: &str, key: &str) -> Result<Option<String>, String> {
    let chars: Vec<char> = json.chars().collect();
    let mut i = skip_ws(&chars, 0);
    if chars.get(i) != Some(&'{') {
        return Err("expected a top-level JSON object".to_string());
    }
    i = skip_ws(&chars, i + 1);
    let mut found: Option<String> = None;
    if chars.get(i) != Some(&'}') {
        loop {
            i = skip_ws(&chars, i);
            let (k, next) = parse_string(&chars, i)?;
            i = skip_ws(&chars, next);
            if chars.get(i) != Some(&':') {
                return Err("expected ':' after an object key".to_string());
            }
            let value_start = skip_ws(&chars, i + 1);
            let value_end = skip_value(&chars, value_start)?;
            if k == key {
                // last-wins: see doc comment above.
                found = Some(chars[value_start..value_end].iter().collect());
            }
            i = skip_ws(&chars, value_end);
            match chars.get(i) {
                Some(',') => {
                    i += 1;
                }
                Some('}') => {
                    i += 1;
                    break;
                }
                _ => return Err("expected ',' or '}' in the top-level object".to_string()),
            }
        }
    } else {
        i += 1;
    }
    let end = skip_ws(&chars, i);
    if end != chars.len() {
        return Err("trailing content after the top-level object".to_string());
    }
    Ok(found)
}

/// [`extract_top_level_raw`] for the one field API-REQ-4/5's query
/// envelope names, typed as the JSON string the grammar requires
/// (`Ok(None)` when the object parses but has no `"kind"` key at all; an
/// `Err` when it is present but is not a string).
pub(crate) fn extract_top_level_kind(query_json: &str) -> Result<Option<String>, String> {
    match extract_top_level_raw(query_json, "kind")? {
        None => Ok(None),
        Some(raw) => {
            let raw_chars: Vec<char> = raw.chars().collect();
            parse_string(&raw_chars, 0)
                .map(|(value, _)| Some(value))
                .map_err(|_| "\"kind\" must be a JSON string".to_string())
        }
    }
}

/// [`extract_top_level_raw`], generalized from [`extract_top_level_kind`]
/// to an arbitrary field name — the shape the `"diagnostics"` query kind's
/// own `class`/`min_severity` filter fields need (App L C.6.2:
/// `diagnostics{slide?, class?, min_severity?}`), and that `extract_top_
/// level_kind` could itself have been expressed in terms of; left as two
/// separate functions rather than folding `extract_top_level_kind` into a
/// one-line wrapper around this one so `extract_top_level_kind`'s own
/// error message (`"\"kind\" must be a JSON string"`, asserted verbatim by
/// this module's own tests) stays exactly as it already was rather than
/// picking up this function's more generic, key-parameterized wording.
pub(crate) fn extract_top_level_string(json: &str, key: &str) -> Result<Option<String>, String> {
    match extract_top_level_raw(json, key)? {
        None => Ok(None),
        Some(raw) => {
            let raw_chars: Vec<char> = raw.chars().collect();
            parse_string(&raw_chars, 0)
                .map(|(value, _)| Some(value))
                .map_err(|_| format!("field {key:?} must be a JSON string"))
        }
    }
}

/// [`extract_top_level_raw`] typed as a JSON **integer** — the shape
/// [`crate::engine::Engine::thumbnail_png`]'s `max_edge` option needs
/// (SPEC-05 RN-REQ-8's "`max_edge` $\le$ 0 is `E_INVALID_ARG`" is the
/// *caller's* check, deliberately not this function's: a `0` or `-1` that
/// really is in the JSON must reach the caller as a value so the caller can
/// produce that specific catalog error, rather than being flattened into a
/// generic parse failure here).
///
/// Only the integer subset of JSON numbers is accepted. `1.9`, `1e3`,
/// `"256"`, `true`, `null`, `[256]` and `{"px":256}` are all rejected, even
/// though [`skip_value`] happily walks past every one of them structurally
/// — a pixel count is a count, and silently truncating `1.9` to `1` (or
/// coercing a stringly-typed `"256"`) is exactly the sort of quiet
/// reinterpretation API-REQ-28's "every argument validated pre-dispatch"
/// rule exists to prevent. Out-of-`i64` values are rejected by the same
/// step, so no caller-supplied digit string can reach the render-scale
/// arithmetic as a wrapped or saturated number.
///
/// **One check, not two.** An earlier draft validated the sign-and-digits
/// shape by hand *before* calling [`str::parse`]. Sabotaging that check
/// away left every test in this module green, which is the definition of
/// dead code: `str::parse::<i64>` already rejects every non-integer form
/// [`skip_value`] can hand us. (`parse` additionally accepts a leading `+`,
/// which `skip_value` itself rejects one step earlier — RFC 8259 has no
/// `+` in its number grammar — so the laxer parser cannot widen what
/// reaches here.) The one deliberate leniency: `skip_value`'s number
/// scanner does not enforce JSON's no-leading-zero rule, so `0256` parses
/// as `256`.
pub(crate) fn extract_top_level_integer(json: &str, key: &str) -> Result<Option<i64>, String> {
    let Some(raw) = extract_top_level_raw(json, key)? else {
        return Ok(None);
    };
    raw.parse::<i64>()
        .map(Some)
        .map_err(|_| format!("field {key:?} must be a JSON integer within i64, got {raw}"))
}

/// Structurally validate an API-REQ-28 options envelope: `opts_json` must
/// be exactly one well-formed JSON object, optionally surrounded by
/// insignificant whitespace, and nothing else. Every field *inside* it is
/// skipped, never inspected — API-REQ-28's own forward-compatibility rule
/// ("Unknown JSON option fields are ignored") makes an options object this
/// engine slice does not understand a non-event, while a caller that
/// passed something that is not an options object at all (a bare string, a
/// truncated object, two top-level values) has made a real, reportable
/// mistake that App. L C.6.4 assigns `E_INVALID_ARG`.
///
/// Uses [`crate::json`]'s shared scanner (`skip_container`/`skip_value`/
/// `parse_string`) — the only one in this workspace. A second,
/// separately-written copy next to its other caller would be a second home
/// for the same string-escape and nesting bugs — the exact trap
/// `skips_a_string_value_containing_braces_and_an_escaped_quote_without_confusion`
/// below exists to pin. This does not make the scanner a general-purpose
/// JSON library (see this module's own doc comment): nothing is
/// materialized, and the function answers exactly one yes/no question
/// about the input's outermost shape.
pub(crate) fn validate_options_object(opts_json: &str) -> Result<(), String> {
    let chars: Vec<char> = opts_json.chars().collect();
    let start = skip_ws(&chars, 0);
    if chars.get(start) != Some(&'{') {
        return Err("opts_json must be a JSON object".to_string());
    }
    let end = skip_ws(&chars, skip_container(&chars, start, '{', '}')?);
    if end != chars.len() {
        return Err("trailing content after the top-level options object".to_string());
    }
    Ok(())
}

// ----------------------------------------------------------- "slide" kind

/// Parse and validate the `"slide"` query kind's own required field
/// (App L C.6.2: `slide{index}`) out of `query_json` (already known to name
/// `"kind":"slide"` by the time [`crate::engine::Engine::model_view`] calls
/// this — this function does not re-check `"kind"` itself). Unlike every
/// `"diagnostics"` filter field ([`parse_diagnostics_filter`]), `"index"` is
/// not optional — `slide{index}` names it as the kind's one positional
/// parameter, not a filter with a sensible default — so a missing field is
/// itself a malformed-params case, the same `E_QUERY` catalog code
/// [`query_error`] already gives a missing/wrong-typed field (App L C.6.2's
/// own error list for `model_view` reads "`E_QUERY` (unknown kind/params —
/// `details.supported` lists them)"; a required param that never arrived is
/// the "unknown ... params" half of that same case). A present-but-negative
/// `"index"` is a value, not a type error — [`extract_top_level_integer`]
/// hands it back rather than failing to parse, exactly as it already does
/// for `"diagnostics"`'s `slide`/`offset`/`limit` fields — and is rejected
/// here with the same `E_QUERY` code rather than being reinterpreted or
/// silently clamped to `0`.
///
/// **Not `E_RANGE` even though the field is a slide index.** A negative or
/// absent `"index"` never named a real number of slides to compare against
/// (there is nothing to be "out of range" *of* yet); `E_RANGE`, with its
/// `details.slide_count` shape, is reserved for a well-formed non-negative
/// index that is merely too large for *this* deck — that check needs the
/// real slide count and so is
/// [`crate::engine::Engine::model_view_slide`]'s own job, once this
/// function has handed back a genuine `u32`.
pub(crate) fn parse_slide_index(query_json: &str) -> Result<u32, XnError> {
    match extract_top_level_integer(query_json, "index").map_err(|r| query_error(&r))? {
        None => Err(query_error(
            "\"index\" is required for the \"slide\" query kind",
        )),
        Some(n) => u32::try_from(n).map_err(|_| {
            query_error(&format!(
                "\"index\" must fit a non-negative 32-bit slide index, got {n}"
            ))
        }),
    }
}

/// A slide's own two identity facts, read off its part's root.
///
/// `hidden` is `p:sld@show` inverted: ECMA's default when the attribute
/// is absent is SHOWN, so absent reads `false` here. `name` is
/// `p:cSld@name`, `None` when unauthored -- distinct from `Some("")`,
/// which is an authored empty name and is reported as one.
/// What a slide is painted on, as the `"slide"` view reports it:
/// `"background":{"kind":..,"srgb":..}`.
///
/// `kind` is `"solid"`, `"gradient"` or `"picture"`. `srgb` is ONE colour
/// that stands for it: the fill itself for a solid, the mean of the stops
/// for a gradient, and `null` for a picture -- whose colours the engine
/// would have to decode the image to know, and does not pretend to.
///
/// **Why the view reports it.** An editor that lays a text field over a
/// shape has to put something behind the letters, and the right thing is
/// what the slide itself puts there. Without this it could only guess
/// from the text's own colour -- light text, so a dark field -- which
/// turned the field black under yellow text on a white slide.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct SlideBackgroundView {
    pub(crate) kind: &'static str,
    pub(crate) srgb: Option<(u8, u8, u8)>,
}

impl SlideBackgroundView {
    /// What an unauthored background resolves to: opaque white
    /// ([`crate::theme::resolve_slide_background`]'s own default).
    pub(crate) const WHITE: Self = Self {
        kind: "solid",
        srgb: Some((255, 255, 255)),
    };

    fn json(self) -> String {
        let srgb = self.srgb.map_or_else(
            || "null".to_string(),
            |(r, g, b)| format!("\"{r:02X}{g:02X}{b:02X}\""),
        );
        format!("{{\"kind\":{},\"srgb\":{srgb}}}", json_string(self.kind))
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct SlideIdentity<'a> {
    /// `p:cSld@name`, verbatim (already unescaped by the parser).
    pub name: Option<&'a str>,
    /// `p:sld@show` is a false value.
    pub hidden: bool,
}

/// The `"slide"` query kind's response body (App L C.6.2: "`slide` \{index\}
/// (shape tree with ObjectIds, resolved bounds if layout has run, authored
/// properties)"), the second of API-REQ-4/5's six named kinds this `Engine`
/// slice answers.
///
/// **Reading the three-clause spec prose into real fields, the same way
/// [`document_response_json`]'s own doc comment reads "counts, sizes, part
/// inventory summary":**
/// - **"shape tree with ObjectIds"** -> `shapes`: one entry per top-level
///   [`ShapeNode`] on the slide, each carrying its own derived
///   [`xenon_model::object_id::ObjectId`] (hex) and its OOXML element name
///   (`node_kind`: `"sp"`/`"pic"`/`"grpSp"`/`"cxnSp"`/`"graphicFrame"` — the
///   B.3 row names `xenon_model::tree`'s own doc comments already use
///   throughout). `p:grpSp` nodes additionally carry their own `children`
///   array, built the same way recursively, so a group nested inside a
///   group still round-trips as a real tree instead of being flattened one
///   level deep. **This is deliberately the address list, not the
///   per-shape record**: xfrm, fill, geometry, placeholder linkage, and
///   text presence are the `"shape"` query kind's own job (App L C.6.2's
///   own next-named kind, and Appendix F's "Reading a ModelView response"
///   walk names those exact fields for it) — duplicating them here would
///   give a caller two homes for the same fact the day either one changes,
///   which is exactly the trap [`document_response_json`]'s own doc comment
///   already avoided for `"meta"`/`"document"`'s shared
///   `slide_count`/`slide_size_emu` pair.
/// - **"resolved bounds if layout has run"** -> omitted entirely, always,
///   by this slice. App L C.6.2's own `model_view` Notes state
///   "`model_view` never triggers layout except `kind:"text"` with
///   `resolved:true`", and this `Engine` retains no layout cache from any
///   *other* call that could have populated one first
///   ([`crate::engine::Engine::compile_timeline`]'s own doc comment: "There
///   is no cache — every call recompiles"). "If layout has run" therefore
///   never holds anywhere in this `Engine` today, so the honest response
///   omits the field rather than inventing a `null`/`false` placeholder for
///   a condition that cannot currently be true — the same "no fabricated
///   placeholder fields" posture [`document_response_json`]'s own doc
///   comment already states.
/// - **"authored properties"** -> `layout_ref`: the slide's own authored
///   `p:sldLayout` relationship, `null` when the edge is absent or does not
///   resolve ([`crate::presentation::Slide::layout_ref`]'s own doc comment:
///   three distinct dangling reasons collapse to `None` there, and DM-A2
///   step 2's own dedicated diagnostics are how a caller tells them apart —
///   not this kind, the same "diagnostics live in their own home" posture
///   `"diagnostics"` itself exists for).
///
/// `object_id`/`part_name` are the slide's own identity — the same
/// [`xenon_model::object_id::ObjectId::derive_part`] every other per-part
/// identity in this crate uses ([`crate::presentation::Slide::id`] is
/// derived identically), so a caller that already has this slide's id from
/// `"document"` or from `typed_slide_order` reads the identical hex string
/// back here.
///
/// `slide_size_emu` is **not** a per-slide fact (OOXML has no `p:sldSz`
/// override at the slide level — one `p:sldSz`, deck-wide), but is included
/// anyway, the same reasoning [`document_response_json`]'s own doc comment
/// already gives for restating it alongside `"meta"`: it is obtained by the
/// caller handing this function the exact value
/// [`crate::engine::Engine::slide_size_emu`] itself returns, never
/// re-derived here, so a caller reading `Engine::slide_size_emu()` directly
/// and one reading it out of a `"slide"` response can never be told two
/// different numbers — the identical non-divergence argument, extended to a
/// third call site.
///
/// Field order and shape are pinned exactly by this module's and
/// `crate::engine`'s own tests, the same posture every other
/// `model_view` response in this module already documents.
// One argument per field of the response, in the response's own order.
#[allow(clippy::too_many_arguments)]
pub(crate) fn slide_response_json(
    index: u32,
    object_id_hex: &str,
    part_name: &str,
    slide_size_emu: (i64, i64),
    identity: SlideIdentity<'_>,
    transition: Option<&SlideTransitionView>,
    notes: Option<&str>,
    background: SlideBackgroundView,
    layout_ref: Option<&SlideLayout>,
    shapes: &[ShapeNode],
) -> String {
    let (cx, cy) = slide_size_emu;
    let layout_ref_json = match layout_ref {
        Some(layout) => format!(
            "{{\"object_id\":{},\"part_name\":{}}}",
            json_string(&layout.id.to_hex()),
            json_string(&layout.part_name)
        ),
        None => "null".to_string(),
    };
    let mut shapes_json = String::new();
    for (i, node) in shapes.iter().enumerate() {
        if i > 0 {
            shapes_json.push(',');
        }
        shapes_json.push_str(&shape_node_summary_json(node));
    }
    let name_json = identity
        .name
        .map_or_else(|| "null".to_string(), json_string);
    let transition_json = transition.map_or_else(|| "null".to_string(), transition_json);
    let notes_json = notes.map_or_else(|| "null".to_string(), json_string);
    let background_json = background.json();
    format!(
        "{{\"modelview_version\":\"{MODELVIEW_VERSION}\",\"kind\":\"slide\",\"index\":{index},\
         \"object_id\":{},\"part_name\":{},\"slide_size_emu\":{{\"cx\":{cx},\"cy\":{cy}}},\
         \"name\":{name_json},\"hidden\":{},\"transition\":{transition_json},\"notes\":{notes_json},\
         \"background\":{background_json},\
         \"layout_ref\":{layout_ref_json},\"shapes\":[{shapes_json}]}}",
        json_string(object_id_hex),
        json_string(part_name),
        identity.hidden
    )
}

/// A slide's transition as the `"slide"` view reports it: `null` when the
/// slide has none, else every fact `set_slide_transition` and
/// `set_slide_advance` can set, in their own vocabulary, so what a caller
/// reads is what it can write back.
fn transition_json(t: &SlideTransitionView) -> String {
    let opt = |v: Option<String>| v.unwrap_or_else(|| "null".to_string());
    format!(
        "{{\"effect\":{},\"direction\":{},\"through_black\":{},\"speed\":{},\
         \"advance_on_click\":{},\"advance_after_ms\":{}}}",
        json_string(&t.effect),
        opt(t.direction.map(json_string)),
        t.through_black,
        json_string(t.speed.name()),
        t.advance_on_click,
        opt(t.advance_after_ms.map(|ms| ms.to_string())),
    )
}

/// One `"shapes"` entry — see [`slide_response_json`]'s own doc comment for
/// why this is deliberately an address (id + OOXML element name + real tree
/// structure for groups), not a per-shape record. Recurses into each
/// [`ShapeNode::Group`]'s own `children` in document order, the same
/// depth-first descent into `p:grpSp` `crate::engine`'s own (private)
/// `find_shape_by_hex` already uses to resolve transaction targets — not a
/// second traversal that could disagree about ordering.
fn shape_node_summary_json(node: &ShapeNode) -> String {
    let object_id = json_string(&node.id().to_hex());
    match node {
        ShapeNode::Shape(_) => format!("{{\"object_id\":{object_id},\"node_kind\":\"sp\"}}"),
        ShapeNode::Picture(_) => format!("{{\"object_id\":{object_id},\"node_kind\":\"pic\"}}"),
        ShapeNode::Connector(_) => {
            format!("{{\"object_id\":{object_id},\"node_kind\":\"cxnSp\"}}")
        }
        ShapeNode::GraphicFrame(_) => {
            format!("{{\"object_id\":{object_id},\"node_kind\":\"graphicFrame\"}}")
        }
        ShapeNode::Group(group) => {
            let mut children_json = String::new();
            for (i, child) in group.children.iter().enumerate() {
                if i > 0 {
                    children_json.push(',');
                }
                children_json.push_str(&shape_node_summary_json(child));
            }
            format!(
                "{{\"object_id\":{object_id},\"node_kind\":\"grpSp\",\"children\":[{children_json}]}}"
            )
        }
    }
}

// ---------------------------------------------------- "diagnostics" kind

/// The `"diagnostics"` query kind's parsed, validated filters (App L
/// C.6.2: `diagnostics{slide?, class?, min_severity?}`) plus the
/// pagination pair every list-shaped `model_view` response shares
/// (spec07.tex API-REQ-4/5: "pagination \{offset, limit\} -> \{items,
/// total\} on list-shaped responses" — `offset`/`limit` are siblings of
/// `kind` in the envelope, not nested inside the kind-specific filters, so
/// they are read the same way for every future list kind, not just this
/// one). `offset`/`limit` themselves are parsed by [`parse_list_pagination`]
/// — the shared parser this struct's own pagination pair moved into when
/// `"document"` became the second list kind to need it.
#[derive(Debug, Clone, Copy)]
pub(crate) struct DiagnosticsFilter {
    /// Matched against [`xenon_verify::diagnostic::Diagnostic::slide`]
    /// **as that field itself is numbered**: real slides 1-based in
    /// presentation order, `0` for a document-level finding
    /// ([`xenon_verify::diagnostic::Diagnostic`]'s own doc comment; see
    /// [`crate::engine::Engine::model_view_diagnostics`]'s doc comment for
    /// why this deliberately does *not* follow API-REQ-4/5's "indexes are
    /// 0-based everywhere" rule that governs the `"slide"` *query kind*
    /// instead).
    pub(crate) slide: Option<u32>,
    pub(crate) class: Option<DiagnosticClass>,
    /// Inclusive severity floor: a diagnostic passes when its own
    /// severity is *at least as severe* as this one. [`Severity`]'s
    /// derived `Ord` is `Error < Warning < Info` (declared most-severe
    /// first, DX-REQ-8's own scale), so "at least as severe as
    /// `min_severity`" is `diagnostic.severity <= min_severity` — e.g.
    /// `min_severity:"warning"` keeps `warning` and `error` records and
    /// drops `info` ones. Documented here because spec07.tex/App L C.6.2
    /// name the field but do not spell out its comparison direction.
    pub(crate) min_severity: Option<Severity>,
    pub(crate) offset: usize,
    /// `None` when the caller supplied no `"limit"` at all — distinct from
    /// `Some(0)`, a caller that explicitly asked for zero items (a valid
    /// "just tell me the total" request). See
    /// [`crate::engine::Engine::model_view_diagnostics`]'s own doc comment
    /// for what the response's own echoed `"limit"` field reports in the
    /// `None` case.
    pub(crate) limit: Option<usize>,
}

/// [`Severity::as_str`]'s inverse — no `FromStr`/registry exists on
/// [`Severity`] itself (it is a 3-variant enum in `xenon-verify`, not a
/// table this crate owns), so the three wire spellings are matched here,
/// literally, once.
fn severity_from_str(s: &str) -> Option<Severity> {
    match s {
        "error" => Some(Severity::Error),
        "warning" => Some(Severity::Warning),
        "info" => Some(Severity::Info),
        _ => None,
    }
}

/// Parse and validate the `"diagnostics"` query kind's own fields out of
/// `query_json` (already known to name `"kind":"diagnostics"` by the time
/// [`crate::engine::Engine::model_view`] calls this — this function does
/// not re-check `"kind"` itself). Every field is optional; a present-but-
/// wrong-shaped field (a non-string `"class"`, an unrecognized class or
/// severity spelling, a negative `"slide"`/`"offset"`/`"limit"`) is a
/// caller mistake, not a silent filter that would just match nothing — App
/// L C.6.2's own error list for `model_view` is `E_QUERY` (unknown
/// kind/params), `E_UNKNOWN_OBJECT`, `E_RANGE`; an unrecognized *param
/// value* is the "unknown ... params" half of that `E_QUERY` case, so it
/// reuses [`query_error`] exactly as a malformed envelope or an
/// unrecognized `"kind"` string already does.
pub(crate) fn parse_diagnostics_filter(query_json: &str) -> Result<DiagnosticsFilter, XnError> {
    let slide = match extract_top_level_integer(query_json, "slide").map_err(|r| query_error(&r))? {
        None => None,
        Some(n) => Some(u32::try_from(n).map_err(|_| {
            query_error(&format!(
                "\"slide\" must fit a non-negative 32-bit slide number, got {n}"
            ))
        })?),
    };

    let class = match extract_top_level_string(query_json, "class").map_err(|r| query_error(&r))? {
        None => None,
        Some(s) => Some(
            DiagnosticClass::ALL
                .into_iter()
                .find(|c| c.as_str() == s)
                .ok_or_else(|| {
                    query_error(&format!(
                        "\"class\" {s:?} is not a recognized diagnostic class"
                    ))
                })?,
        ),
    };

    let min_severity =
        match extract_top_level_string(query_json, "min_severity").map_err(|r| query_error(&r))? {
            None => None,
            Some(s) => Some(severity_from_str(&s).ok_or_else(|| {
                query_error(&format!(
                    "\"min_severity\" {s:?} is not a recognized severity"
                ))
            })?),
        };

    // The shared list-kind pagination pair, now parsed by the one parser
    // every list kind uses ([`parse_list_pagination`]'s own doc comment)
    // — this used to be two inline blocks here, moved out verbatim when
    // `"document"` became the second list kind to honor `offset`/`limit`.
    let pagination = parse_list_pagination(query_json)?;

    Ok(DiagnosticsFilter {
        slide,
        class,
        min_severity,
        offset: pagination.offset,
        limit: pagination.limit,
    })
}

/// The `"diagnostics"` query kind's response body (App L C.6.2: list kinds
/// return `{items,total,offset,limit}`, alongside the `modelview_version`/
/// `kind` envelope every response carries). `items` is already the
/// caller's requested page — this function paginates nothing itself, it
/// only serializes: each item is [`Diagnostic::to_json`]'s own Appendix E
/// per-record shape (canonicalized via [`xenon_verify::json::JsonValue::
/// to_canonical_string`], the same writer `Report::to_json_string` uses),
/// so a record read out of this response and the same record read out of
/// `Engine::verify`'s own report JSON are byte-identical.
///
/// `total` is the count *after* filtering, *before* `offset`/`limit` were
/// applied (so a caller can page through the full filtered set); `offset`
/// and `limit` echo back what was actually applied — see
/// [`crate::engine::Engine::model_view_diagnostics`]'s own doc comment for
/// what `limit` reports when the caller supplied none.
pub(crate) fn diagnostics_response_json(
    items: &[&Diagnostic],
    total: usize,
    offset: usize,
    limit: usize,
) -> String {
    let mut items_json = String::new();
    for (i, diag) in items.iter().enumerate() {
        if i > 0 {
            items_json.push(',');
        }
        items_json.push_str(&diag.to_json().to_canonical_string());
    }
    format!(
        "{{\"modelview_version\":\"{MODELVIEW_VERSION}\",\"kind\":\"diagnostics\",\"items\":[{items_json}],\
         \"total\":{total},\"offset\":{offset},\"limit\":{limit}}}"
    )
}

/// [`extract_top_level_kind`], mapped to the [`XnError`] the caller-facing
/// [`crate::engine::Engine::model_view`] needs: a missing `"kind"` field
/// gets the same treatment as a parse failure (both are "this request does
/// not name a query kind"), per [`query_error`]'s own doc comment.
pub(crate) fn parse_query_kind(query_json: &str) -> Result<String, XnError> {
    match extract_top_level_kind(query_json) {
        Ok(Some(kind)) => Ok(kind),
        Ok(None) => Err(query_error("query_json has no \"kind\" field")),
        Err(reason) => Err(query_error(&reason)),
    }
}

// ---------------------------------------------------------- "shape" kind

/// Parse the `"shape"` query kind's own `object_id` field (App L C.6.2:
/// `shape{object_id}`) out of `query_json` (already known to name
/// `"kind":"shape"` by the time [`crate::engine::Engine::model_view`]
/// calls this — this function does not re-check `"kind"` itself). A
/// missing or non-string `"object_id"` is the "malformed ... params" half
/// of App L C.6.2's `E_QUERY` case, same posture
/// [`parse_diagnostics_filter`] already has for its own filter fields.
pub(crate) fn parse_shape_query(query_json: &str) -> Result<String, XnError> {
    match extract_top_level_string(query_json, "object_id").map_err(|r| query_error(&r))? {
        None => Err(query_error(
            "\"shape\" query requires an \"object_id\" field",
        )),
        Some(id) => Ok(id),
    }
}

/// App L C.6.2's `E_UNKNOWN_OBJECT`: `object_id` parsed fine but names no
/// shape on any slide this `Engine` holds.
pub(crate) fn unknown_object_error(object_id: &str) -> XnError {
    XnError::new(
        XnCode::UnknownObject,
        "model_view",
        format!("no shape with object_id {object_id:?} found on any slide"),
    )
}

/// One [`find_shape_by_id`] search outcome: either the real, answerable
/// `Shape`/`Connector` node (both lift to the identical
/// [`xenon_model::tree::Shape`] type — see [`ShapeNode`]'s own doc
/// comment), or an honest record that a *different* real shape-tree node
/// kind (`p:pic`/`p:grpSp`/`p:graphicFrame`) matched `object_id` instead.
/// Keeping the two apart is what lets
/// [`crate::engine::Engine::model_view_shape`] distinguish "no such
/// object" ([`unknown_object_error`], `E_UNKNOWN_OBJECT`) from "object
/// exists, this run's `\"shape\"` slice does not model that node kind yet"
/// (`E_QUERY`, same "recognized but not covered by this slice" honesty as
/// [`not_yet_implemented_error`], just at object- rather than
/// kind-granularity) — never silently answering with fabricated/partial
/// fields for a struct shape (`Picture`/`GraphicFrame`/`GroupShape`, in
/// [`xenon_model::tree`]) this response was never designed against.
pub(crate) enum ShapeSearchResult<'a> {
    /// A `p:sp` or `p:cxnSp` node.
    Shape(&'a Shape),
    /// A `p:pic` node. The `"shape"` query answers for it -- a picture has
    /// a name, a box and a place in the drawing order like any shape, and a
    /// caller that cannot read those cannot select or move it. The `"text"`
    /// query does not: a picture holds no text.
    Picture(&'a xenon_model::tree::Picture),
    /// A `p:graphicFrame` node: a table, a chart or a diagram. The
    /// `"shape"` query answers for it the way it does for a picture.
    GraphicFrame(&'a xenon_model::tree::GraphicFrame),
    /// A `p:grpSp` node. The `"shape"` query answers for it too: a group
    /// is one thing to select and move.
    Group(&'a xenon_model::tree::GroupShape),
}

impl ShapeSearchResult<'_> {
    /// The node kind, as an error message names it.
    pub(crate) fn label(&self) -> &'static str {
        match self {
            ShapeSearchResult::Shape(_) => "shape",
            ShapeSearchResult::Picture(_) => "picture",
            ShapeSearchResult::GraphicFrame(_) => "graphicFrame",
            ShapeSearchResult::Group(_) => "group",
        }
    }
}

/// Depth-first search of `nodes` (a slide's own top-level
/// [`xenon_model::tree::ShapeTree::shapes`], or a group's own `children`)
/// for the node whose derived [`xenon_model::object_id::ObjectId::to_hex`]
/// equals `target_hex`. Recurses into [`ShapeNode::Group`] (SPEC-01's own
/// nesting — a target object can legally sit inside any depth of groups);
/// every other kind is a leaf for this search. `target_hex` is compared
/// case-sensitively against the derived id's own canonical (lowercase)
/// rendering — callers normalize their own input first (see
/// [`crate::engine::Engine::model_view_shape`]).
pub(crate) fn find_shape_by_id<'a>(
    nodes: &'a [ShapeNode],
    target_hex: &str,
) -> Option<ShapeSearchResult<'a>> {
    for node in nodes {
        if node.id().to_hex() == target_hex {
            return Some(match node {
                ShapeNode::Shape(s) | ShapeNode::Connector(s) => ShapeSearchResult::Shape(s),
                ShapeNode::Picture(p) => ShapeSearchResult::Picture(p),
                ShapeNode::GraphicFrame(gf) => ShapeSearchResult::GraphicFrame(gf),
                ShapeNode::Group(g) => ShapeSearchResult::Group(g),
            });
        }
        if let ShapeNode::Group(g) = node {
            if let Some(found) = find_shape_by_id(&g.children, target_hex) {
                return Some(found);
            }
        }
    }
    None
}

/// The `"shape"` query kind's resolved `xfrm` fields (App F.372's
/// annotated `"shape"` response walk: `off`, `ext`, `rot_60kdeg`,
/// `flip_h`, `flip_v`, `provenance`) — a plain value bag
/// [`crate::engine::Engine::model_view_shape`] fills in from
/// [`xenon_layout::scene::ResolvedShape`] (the values: guaranteed
/// identical to what [`xenon_layout::scene::resolve_scene_with_chain`]
/// itself computed for this shape, since that is exactly where they come
/// from) plus a `provenance` derived separately (own `a:xfrm` vs. a
/// matched placeholder's, at layout or master level — see that method's
/// own doc comment for the derivation, since
/// [`xenon_layout::scene::resolve_scene_with_chain`] does not itself tag
/// provenance).
pub(crate) struct ShapeXfrmView {
    pub(crate) off: (i64, i64),
    pub(crate) ext: (i64, i64),
    pub(crate) rot_60kdeg: i64,
    pub(crate) flip_h: bool,
    pub(crate) flip_v: bool,
    /// One of `"slide"`, `"layout"`, `"master"`.
    pub(crate) provenance: &'static str,
}

/// The `"shape"` query kind's resolved `geometry` fields (App F.372:
/// `{kind, preset, adjust}`). `kind` is one of `"preset"` (an `a:prstGeom`
/// child), `"custom"` (an `a:custGeom` child, no `a:prstGeom`), or
/// `"none"` (neither — a legal, if unusual, state: e.g. a shape relying
/// entirely on a style-matrix effect reference, [`prst_geom_kind`]'s own
/// doc comment names the same case). `"none"` is reported honestly rather
/// than defaulted to `"preset"`/`"rect"` the way
/// [`crate::shape_kind::shape_path_kind`]'s *raster-path-selection*
/// fallback does — that default is a documented under-approximation for
/// "what should the raster backend paint", a different question from "what
/// did the document actually author", which is this field's job.
///
/// [`prst_geom_kind`]: crate::shape_kind::prst_geom_kind
pub(crate) struct ShapeGeometryView {
    pub(crate) kind: &'static str,
    pub(crate) preset: Option<String>,
    /// `<a:avLst><a:gd name="..." fmla="val N"/>...</a:avLst>` guides, in
    /// document order — empty (not merely absent) for a `kind:"preset"`
    /// shape with no guide overrides (an authored empty `<a:avLst/>`, or
    /// no `<a:avLst>` at all — ECMA's own "every guide takes its preset
    /// default" case).
    pub(crate) adjust: Vec<(String, i64)>,
}

/// The `"shape"` query kind's resolved `fill` fields (App F.372:
/// `{resolved, provenance}`). `resolved` is `None` when nothing resolved —
/// deliberately not distinguished further (an authored `a:noFill`, an
/// unmodeled `a:gradFill`/`a:blipFill`/`a:pattFill`, or truly no fill
/// authored anywhere in the chain this scope reads all collapse to the
/// same "nothing to report" answer, since none of
/// [`crate::theme::resolve_shape_fill`]/[`crate::theme::
/// resolve_shape_fill_full`] — the two calls this view is built from —
/// expose which case fired). `provenance` is `"own"` (the shape's own
/// direct/literal fill resolved), `"theme.fillStyleLst[N]"` (the
/// `p:style/a:fillRef` style-matrix tier resolved instead), or `"none"`
/// (nothing resolved).
pub(crate) struct ShapeFillView {
    pub(crate) resolved: Option<(u8, u8, u8, u8)>,
    pub(crate) provenance: String,
}

/// Find `text`'s element start (`text` is expected to begin with `<`,
/// possibly with a leading `<?xml`-free, whitespace-free unknown-bag
/// entry span — [`xenon_xml::emit::UnknownChild::bytes`]'s own doc
/// comment: "the child's exact source bytes ... verbatim") and return its
/// **local** name (namespace prefix, if any, stripped) — `"prstGeom"` for
/// `<a:prstGeom ...>`, never the raw `"a:prstGeom"`. `None` when `text`
/// does not start with a `<` at all (defensive; every real
/// [`xenon_xml::emit::UnknownChild::bytes`] entry does).
///
/// **Deliberately not [`crate::shape_kind`]'s own private
/// `element_local_name`** — that helper is not `pub`, and this module may
/// not edit `shape_kind.rs` to change that (this run's own scope line);
/// this is a fresh, independent implementation of the identical "read the
/// tag name, strip any namespace prefix" idea, over the same
/// [`xenon_xml::emit::UnknownBag`] entry shape, not a shared one — see
/// this module's own doc comment for why a second small scanner here is
/// an accepted, disclosed tradeoff rather than a drift risk (the two never
/// call into each other, and each has its own tests).
fn xml_local_element_name(text: &str) -> Option<&str> {
    let after_lt = text.strip_prefix('<')?;
    let end = after_lt.find(|c: char| c.is_whitespace() || c == '/' || c == '>')?;
    let full = &after_lt[..end];
    Some(match full.rfind(':') {
        Some(i) => &full[i + 1..],
        None => full,
    })
}

/// `text`'s own opening tag span, `<...>` inclusive of the closing `>`
/// (which for a self-closing element is the `/>` itself) — the substring
/// [`xml_tag_attr_value`] scans, so an attribute-shaped substring that
/// happens to appear inside a *child* element or text content later in
/// `text` can never be mistaken for one of this element's own attributes.
fn xml_opening_tag(text: &str) -> &str {
    match text.find('>') {
        Some(i) => &text[..=i],
        None => text,
    }
}

/// Scan `tag` (an opening-tag span, [`xml_opening_tag`]) for
/// `attr="value"` or `attr='value'` and return `value` verbatim (no entity
/// decoding — every real attribute value this function is used against,
/// `@prst`/`@name`/`@fmla`, is ECMA-376 plain-token-or-numeric grammar with
/// no XML entities ever legally embedded). **Narrow, disclosed scanning**
/// (this module's own doc comment's "no general XML parser" posture, same
/// technique [`crate::shape_kind`]'s own `extract_own_attr` already uses
/// one crate-private level down, freshly written here — see
/// [`xml_local_element_name`]'s own doc comment for why this is a second,
/// independent implementation rather than a shared one): a hypothetical
/// attribute whose name is a *suffix* of `attr` (e.g. a fictitious
/// `xprst="q"` while searching for `prst=`) would false-match; every real
/// attribute name this function is ever searched for (`prst`, `name`,
/// `fmla`) is not a suffix of any other real `a:prstGeom`/`a:gd` attribute
/// in ECMA-376, so this narrowing is never actually reachable against real
/// documents.
fn xml_tag_attr_value(tag: &str, attr: &str) -> Option<String> {
    for quote in ['"', '\''] {
        let needle = format!("{attr}={quote}");
        if let Some(start) = tag.find(&needle) {
            let value_start = start + needle.len();
            let rest = &tag[value_start..];
            if let Some(end) = rest.find(quote) {
                return Some(rest[..end].to_string());
            }
        }
    }
    None
}

/// Scan `prst_geom_text` (a captured `<a:prstGeom>...</a:prstGeom>` span,
/// self-closing or not) for every `<a:gd name="..." fmla="..."/>` guide
/// (ECMA-376 `CT_GeomGuide`, `a:avLst`'s own children), in document order.
/// **`fmla`'s value is read as "the last whitespace-separated token,
/// parsed as `i64`"** — exact for the overwhelmingly common authored form
/// `fmla="val N"` (every guide override PowerPoint itself ever authors),
/// and a disclosed narrowing (not a crash) for the eleven other ECMA-376
/// formula operators (`"*/ N"`, `"+- N"`, `"abs N"`, ...): those still
/// yield *a* trailing operand, just not literally "this guide's own
/// value" the way `"val N"` gives. A guide whose `fmla` has no trailing
/// integer token at all (malformed authoring) is skipped, not fabricated
/// as `0`.
fn xml_av_lst_guides(prst_geom_text: &str) -> Vec<(String, i64)> {
    let mut guides = Vec::new();
    let mut search_from = 0usize;
    while let Some(rel) = prst_geom_text[search_from..].find("<a:gd") {
        let gd_start = search_from + rel;
        let after = gd_start + "<a:gd".len();
        let is_real_start = matches!(
            prst_geom_text.as_bytes().get(after),
            Some(b' ' | b'\t' | b'\r' | b'\n' | b'/' | b'>')
        );
        if !is_real_start {
            search_from = after;
            continue;
        }
        let Some(tag_end_rel) = prst_geom_text[gd_start..].find('>') else {
            break;
        };
        let tag_end = gd_start + tag_end_rel + 1;
        let tag = &prst_geom_text[gd_start..tag_end];
        if let (Some(name), Some(fmla)) = (
            xml_tag_attr_value(tag, "name"),
            xml_tag_attr_value(tag, "fmla"),
        ) {
            if let Some(value) = fmla.split_whitespace().last().and_then(|t| t.parse().ok()) {
                guides.push((name, value));
            }
        }
        search_from = tag_end;
    }
    guides
}

/// [`ShapeGeometryView`]'s own builder: scan `sp_pr_bag` (a shape's own
/// `p:spPr` [`UnknownBag`] — `prstGeom`/`custGeom` are not in
/// `xenon-model`'s P0 typed [`xenon_model::tree::SpPr`] subset, same "not
/// yet named by the spec, so not yet typed" posture
/// [`crate::shape_kind`]'s own module doc comment already states) for its
/// `a:prstGeom` or `a:custGeom` child.
pub(crate) fn shape_geometry_from_sp_pr_bag(sp_pr_bag: &UnknownBag) -> ShapeGeometryView {
    for entry in sp_pr_bag.entries() {
        let Ok(text) = std::str::from_utf8(&entry.bytes) else {
            continue;
        };
        match xml_local_element_name(text) {
            Some("prstGeom") => {
                let preset = xml_tag_attr_value(xml_opening_tag(text), "prst");
                let adjust = xml_av_lst_guides(text);
                return ShapeGeometryView {
                    kind: "preset",
                    preset,
                    adjust,
                };
            }
            Some("custGeom") => {
                return ShapeGeometryView {
                    kind: "custom",
                    preset: None,
                    adjust: Vec::new(),
                };
            }
            _ => {}
        }
    }
    ShapeGeometryView {
        kind: "none",
        preset: None,
        adjust: Vec::new(),
    }
}

/// The `"shape"` query kind's response body (App L C.6.2 grammar; App
/// F.372's annotated walk pins the exact field set/names this function
/// reproduces: `object_id`, `cnvpr_id`, `name`, `placeholder{type,idx}`,
/// `xfrm{off,ext,rot_60kdeg,flip_h,flip_v,provenance}`,
/// `geometry{kind,preset,adjust}`, `fill{resolved,provenance}`,
/// `has_text`, `z_index`, `diagnostic_ids[]`, `source{part}`), alongside
/// the `modelview_version`/`kind` envelope every response carries.
/// Every input is already resolved by the caller
/// ([`crate::engine::Engine::model_view_shape`]) — this function only
/// formats, the same "input-gathering/output-formatting split"
/// [`document_response_json`]'s own doc comment already names.
///
/// `xfrm`/`z_index` are `null` together, never one without the other: both
/// come from the same [`xenon_layout::scene::resolve_scene_with_chain`]
/// lookup, and a shape absent from that resolved scene (SPEC-04's own
/// "diagnosed or skipped, never placed at a fabricated origin" rule for a
/// shape with no `a:xfrm` anywhere in its own-or-placeholder chain) has
/// neither a transform nor a z-order position to report.
#[allow(clippy::too_many_arguments)]
pub(crate) fn shape_response_json(
    object_id_hex: &str,
    cnvpr_id: u32,
    name: &str,
    hidden: bool,
    placeholder: Option<&PhRef>,
    xfrm: Option<&ShapeXfrmView>,
    bounds: Option<(i64, i64, i64, i64)>,
    frame: Option<&str>,
    placed: Option<(i64, i64, i64, i64, i64)>,
    crop: Option<(i32, i32, i32, i32)>,
    geometry: &ShapeGeometryView,
    fill: &ShapeFillView,
    has_text: bool,
    z_index: Option<usize>,
    diagnostic_ids: &[String],
    part_name: &str,
) -> String {
    let placeholder_json = match placeholder {
        None => "null".to_string(),
        Some(ph) => {
            let ty = ph
                .ph_type
                .as_deref()
                .map_or_else(|| "null".to_string(), json_string);
            let idx = ph.idx.map_or_else(|| "null".to_string(), |i| i.to_string());
            format!("{{\"type\":{ty},\"idx\":{idx}}}")
        }
    };
    let xfrm_json = match xfrm {
        None => "null".to_string(),
        Some(x) => format!(
            "{{\"off\":{{\"x\":{},\"y\":{}}},\"ext\":{{\"cx\":{},\"cy\":{}}},\
             \"rot_60kdeg\":{},\"flip_h\":{},\"flip_v\":{},\"provenance\":{}}}",
            x.off.0,
            x.off.1,
            x.ext.0,
            x.ext.1,
            x.rot_60kdeg,
            x.flip_h,
            x.flip_v,
            json_string(x.provenance)
        ),
    };
    // Where the object is ON THE SLIDE, in slide EMUs, after every group it
    // sits in has been applied: the smallest upright box round it. `xfrm`
    // is in the coordinates of the object's own parent (a group's child
    // space), which is what a transform op takes; this is what a caller
    // drawing an outline over the slide needs.
    // "placed": the object as it lies on the slide -- its box unturned
    // about its own centre, and its whole turning, groups included.
    // "bounds" is the upright box round that.
    let placed_json = placed.map_or_else(
        || "null".to_string(),
        |(x, y, cx, cy, rot)| {
            format!("{{\"x\":{x},\"y\":{y},\"cx\":{cx},\"cy\":{cy},\"rot_60kdeg\":{rot}}}")
        },
    );
    // "crop": a picture's `a:srcRect`, each side in thousandths of a
    // percent of the image, inward from that edge; null for anything
    // that is not a picture.
    let crop_json = crop.map_or_else(
        || "null".to_string(),
        |(l, t, r, b)| format!("{{\"l\":{l},\"t\":{t},\"r\":{r},\"b\":{b}}}"),
    );
    let bounds_json = bounds.map_or_else(
        || "null".to_string(),
        |(x, y, cx, cy)| format!("{{\"x\":{x},\"y\":{y},\"cx\":{cx},\"cy\":{cy}}}"),
    );
    // What a graphic frame holds -- "table", "chart", "diagram" or
    // "other" -- read from its `a:graphicData@uri`; `null` for anything that
    // is not a frame. A caller needs it because the kinds behave differently:
    // a table's size comes from its columns and rows, so stretching its
    // frame changes nothing on the slide, while a chart fills its frame.
    let frame_json = frame.map_or_else(|| "null".to_string(), json_string);
    let adjust_json = {
        let entries: Vec<String> = geometry
            .adjust
            .iter()
            .map(|(k, v)| format!("{}:{v}", json_string(k)))
            .collect();
        format!("{{{}}}", entries.join(","))
    };
    let preset_json = geometry
        .preset
        .as_deref()
        .map_or_else(|| "null".to_string(), json_string);
    let geometry_json = format!(
        "{{\"kind\":{},\"preset\":{preset_json},\"adjust\":{adjust_json}}}",
        json_string(geometry.kind)
    );
    let fill_resolved_json = match fill.resolved {
        None => "null".to_string(),
        Some((r, g, b, a)) => format!(
            "{{\"kind\":\"solid\",\"srgb\":{},\"alpha\":{a}}}",
            json_string(&format!("{r:02X}{g:02X}{b:02X}"))
        ),
    };
    let fill_json = format!(
        "{{\"resolved\":{fill_resolved_json},\"provenance\":{}}}",
        json_string(&fill.provenance)
    );
    let diagnostic_ids_json: Vec<String> = diagnostic_ids.iter().map(|d| json_string(d)).collect();
    format!(
        "{{\"modelview_version\":\"{MODELVIEW_VERSION}\",\"kind\":\"shape\",\"object_id\":{},\"cnvpr_id\":{cnvpr_id},\
         \"name\":{},\"hidden\":{hidden},\"placeholder\":{placeholder_json},\"xfrm\":{xfrm_json},\
         \"bounds\":{bounds_json},\"frame\":{frame_json},\"placed\":{placed_json},\"crop\":{crop_json},\
         \"geometry\":{geometry_json},\"fill\":{fill_json},\"has_text\":{has_text},\
         \"z_index\":{},\"diagnostic_ids\":[{}],\"source\":{{\"part\":{}}}}}",
        json_string(object_id_hex),
        json_string(name),
        z_index.map_or_else(|| "null".to_string(), |z| z.to_string()),
        diagnostic_ids_json.join(","),
        json_string(part_name),
    )
}

// ----------------------------------------------------------- "text" kind

/// Parse the `"text"` query kind's own `object_id` field (App L C.6.2:
/// `text{object_id}`) out of `query_json` — identical grammar and error
/// posture to [`parse_shape_query`] (a missing/non-string `object_id` is
/// the "malformed ... params" half of `E_QUERY`), restated as its own
/// function — not a shared helper parameterized by kind name — so this
/// kind's own error message names `"text"`, not `"shape"` (this module's
/// own tests below assert on the exact wording, and a caller debugging a
/// malformed request benefits from the message naming the query they
/// actually sent).
pub(crate) fn parse_text_query(query_json: &str) -> Result<String, XnError> {
    match extract_top_level_string(query_json, "object_id").map_err(|r| query_error(&r))? {
        None => Err(query_error(
            "\"text\" query requires an \"object_id\" field",
        )),
        Some(id) => Ok(id),
    }
}

/// [`AlignKind`] -> App L C.6.2's own wire spelling (its worked example's
/// `"align":"ctr"`) — ECMA's `ST_TextAlignType` lexical space, the same
/// seven-value table [`crate::text`]'s own (private) `align_kind_from_str`
/// inverts for parsing. Duplicated here on the write side rather than
/// shared across the crate-internal module boundary — the same "read and
/// write never share one match arm" posture `xenon_model::lift`'s own
/// `align_kind`/`xenon_model::emit`'s own `align_kind_str` pair already
/// establishes one crate over, and this module's own [`xml_local_element_
/// name`]/`shape_kind::element_local_name` pair establishes in this crate.
pub(crate) fn align_kind_wire_str(kind: AlignKind) -> &'static str {
    match kind {
        AlignKind::Left => "l",
        AlignKind::Center => "ctr",
        AlignKind::Right => "r",
        AlignKind::Justify => "just",
        AlignKind::JustifyLow => "justLow",
        AlignKind::Distribute => "dist",
        AlignKind::ThaiDistribute => "thaiDist",
    }
}

/// [`TextDecoration`] -> this response's own `u`/`strike` wire spelling —
/// both properties share the identical already-collapsed `{none, single,
/// double}` set ([`crate::text::ResolvedRunStyle::underline`]'s own doc
/// comment), so one mapping serves both fields.
pub(crate) fn text_decoration_wire_str(d: TextDecoration) -> &'static str {
    match d {
        TextDecoration::None => "none",
        TextDecoration::Single => "single",
        TextDecoration::Double => "double",
    }
}

/// One run's own resolved properties for the `"text"` query kind's
/// response (App L C.6.2's worked example: `key`, `text`, `props.
/// {sz_centipt,b,...}`) — a plain value bag [`crate::engine::Engine::
/// model_view_text`] fills in from two already-resolved sources:
/// [`crate::text::ResolvedTextRun`] (`text`/`sz_centipt`/`color`) and
/// [`crate::text::ResolvedRunStyle`] (`bold`/`italic`/`underline`/
/// `strike`), plus the run's own `(shape_id, paragraph_index, run_index)`
/// triple formatted as the identical `"<hex>:pN:rN"` transaction-target
/// grammar [`crate::transaction`]'s own `parse_run_target` parses back —
/// App L C.6.2's own "the read surface and the mutation surface share the
/// same addressing by construction".
///
/// **`font` is deliberately absent from this view, and from the emitted
/// JSON — not merely `null`.** App L C.6.2's own worked example shows a
/// `font:{requested,used,provenance}` object naming which *installed*
/// face a caller's requested typeface substituted to. This run's own task
/// scope draws font-substitution provenance as explicitly out of scope —
/// "not something to build" — and this crate has no font-set/
/// substitution-decision state anywhere to answer it honestly from:
/// [`crate::text::ResolvedRunStyle::family`]'s own doc comment documents
/// the bundled-family *resolution* that exists, but which host/bundled
/// face a caller-visible `used` name would report, and under what
/// `provenance` string, is a decision this engine slice never makes or
/// records anywhere. Fabricating a `used` name or a `provenance` string
/// neither this crate nor its caller could stand behind would be strictly
/// worse than the gap being visible — the same "no fabricated placeholder
/// fields" posture [`document_response_json`]'s own doc comment already
/// states for `"document"`'s own omitted `role` column.
pub(crate) struct TextRunView {
    pub(crate) key: String,
    pub(crate) text: String,
    pub(crate) sz_centipt: i32,
    pub(crate) bold: bool,
    pub(crate) italic: bool,
    pub(crate) underline: &'static str,
    pub(crate) strike: &'static str,
    pub(crate) color: (u8, u8, u8, u8),
    /// The typeface NAME this run asks for
    /// ([`crate::text::ResolvedRunStyle::typeface`]): its own
    /// `a:latin@typeface`, else the theme font it inherits; `None` when
    /// neither resolves. Reported as `"typeface"`, beside `props` rather
    /// than inside it.
    ///
    /// This is the *requested* name only -- the half of the
    /// `font:{requested,used,provenance}` object described above that the
    /// engine can stand behind. Which installed or bundled face ends up
    /// drawing the run is still not reported, for the reason given there.
    /// It is here because an editor showing the text while it is typed
    /// had no way to show it in its own font, and so showed every box in
    /// one face until the typing ended.
    pub(crate) typeface: Option<String>,
    /// The run's highlight ([`crate::text::ResolvedRunStyle::highlight`]),
    /// reported as `"highlight":"RRGGBB"` beside `typeface`, `null` when
    /// the run has none. The same six digits `set_run_highlight` takes.
    pub(crate) highlight: Option<(u8, u8, u8)>,
}

/// One paragraph's own resolved alignment plus its full run list — App L
/// C.6.2's worked example's `paragraphs[].{props.{align,provenance},
/// runs}` shape. `index` is the paragraph's own real document index
/// ([`crate::text::ResolvedParagraphAlignProvenance::paragraph_index`]'s
/// own doc comment — every paragraph gets an entry, including one with an
/// empty `runs` array, so a caller can always tell which real `a:p` in the
/// document a given entry came from).
pub(crate) struct TextParagraphView {
    pub(crate) index: u32,
    pub(crate) align: &'static str,
    pub(crate) align_provenance: String,
    pub(crate) runs: Vec<TextRunView>,
    /// The paragraph's resolved bullet, through the same
    /// slide/layout/master chain the renderer resolves it through.
    pub(crate) bullet: TextBulletView,
}

/// A paragraph's bullet as the `"text"` view reports it -- in the very
/// vocabulary `set_paragraph_bullet` ACCEPTS (`"none"`, `{"char":..}`,
/// `{"auto_num":..}`), so what a caller reads here is what it would write
/// to give another paragraph the same bullet.
///
/// **Why the view grew this field.** An editor typing into a bulleted
/// paragraph could not tell it was one: the field it typed in showed no
/// bullet, and a new line made with Enter got none, because nothing told
/// the caller there was one to carry over. The renderer has always known
/// (`crate::text::resolve_slide_paragraph_bullets_with_chain`); this is
/// that same answer, reported.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) enum TextBulletView {
    /// No bullet resolves for this paragraph (or an explicit `a:buNone`).
    #[default]
    None,
    /// `a:buChar@char`.
    Char(String),
    /// `a:buAutoNum@type`, verbatim.
    AutoNum(String),
}

impl TextBulletView {
    fn json(&self) -> String {
        match self {
            TextBulletView::None => "\"none\"".to_string(),
            TextBulletView::Char(c) => format!("{{\"char\":{}}}", json_string(c)),
            TextBulletView::AutoNum(scheme) => format!("{{\"auto_num\":{}}}", json_string(scheme)),
        }
    }
}

/// The `"text"` query kind's response body (App L C.6.2: `text{object_id}`
/// -> "paragraphs/runs with resolved props + provenance and per-run
/// source keys ... for transaction targeting"), alongside the
/// `modelview_version`/`kind` envelope every response carries. Every
/// input is already resolved by the caller
/// ([`crate::engine::Engine::model_view_text`]) — this function only
/// formats, the same "input-gathering/output-formatting split"
/// [`document_response_json`]'s own doc comment already names.
///
/// Field order and shape are pinned exactly by this module's and
/// `crate::engine`'s own tests, the same posture every other
/// `model_view` response in this module already documents.
pub(crate) fn text_response_json(object_id_hex: &str, paragraphs: &[TextParagraphView]) -> String {
    let mut paragraphs_json = String::new();
    for (i, p) in paragraphs.iter().enumerate() {
        if i > 0 {
            paragraphs_json.push(',');
        }
        let mut runs_json = String::new();
        for (j, r) in p.runs.iter().enumerate() {
            if j > 0 {
                runs_json.push(',');
            }
            let (cr, cg, cb, ca) = r.color;
            runs_json.push_str(&format!(
                "{{\"key\":{},\"text\":{},\"props\":{{\"sz_centipt\":{},\"b\":{},\"i\":{},\
                 \"u\":{},\"strike\":{},\"color\":{{\"kind\":\"solid\",\"srgb\":{},\"alpha\":{ca}}}}},\
                 \"typeface\":{},\"highlight\":{}}}",
                json_string(&r.key),
                json_string(&r.text),
                r.sz_centipt,
                r.bold,
                r.italic,
                json_string(r.underline),
                json_string(r.strike),
                json_string(&format!("{cr:02X}{cg:02X}{cb:02X}")),
                r.typeface.as_deref().map_or_else(|| "null".to_string(), json_string),
                r.highlight
                    .map_or_else(|| "null".to_string(), |(hr, hg, hb)| format!("\"{hr:02X}{hg:02X}{hb:02X}\"")),
            ));
        }
        // `bullet` comes AFTER `runs`, outside `props`: it was added later,
        // and every consumer that matches a paragraph by its documented
        // `{"index":..,"props":{..},"runs":[` opening keeps matching.
        paragraphs_json.push_str(&format!(
            "{{\"index\":{},\"props\":{{\"align\":{},\"provenance\":{{\"align\":{}}}}},\"runs\":[{runs_json}],\"bullet\":{}}}",
            p.index,
            json_string(p.align),
            json_string(&p.align_provenance),
            p.bullet.json(),
        ));
    }
    format!(
        "{{\"modelview_version\":\"{MODELVIEW_VERSION}\",\"kind\":\"text\",\"object_id\":{},\"paragraphs\":[{paragraphs_json}]}}",
        json_string(object_id_hex),
    )
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn extracts_kind_from_a_minimal_object() {
        assert_eq!(
            extract_top_level_kind(r#"{"kind":"meta"}"#).unwrap(),
            Some("meta".to_string())
        );
    }

    /// Forward compatibility (API-REQ-28): unrelated fields, including a
    /// nested object and an array, must not break extraction of the one
    /// field this module cares about, regardless of whether "kind" comes
    /// first or last among the object's keys.
    #[test]
    fn ignores_unrelated_fields_of_every_json_type_around_kind() {
        let json = r#"{"index":5,"nested":{"a":[1,2,3],"b":null},"flag":true,"kind":"slide","tail":false}"#;
        assert_eq!(
            extract_top_level_kind(json).unwrap(),
            Some("slide".to_string())
        );
    }

    /// STRUCTURE, not just presence: whitespace (including newlines/tabs)
    /// between every token must not change the parse result.
    #[test]
    fn tolerates_arbitrary_whitespace_between_tokens() {
        let json = "{\n\t \"kind\"\r\n :  \"fonts\"  \n}";
        assert_eq!(
            extract_top_level_kind(json).unwrap(),
            Some("fonts".to_string())
        );
    }

    /// The OVERWRITE bug class this project's standing rule names: two
    /// different `"kind"` values in the same object must resolve
    /// deterministically to the *last* one, not silently keep the first
    /// (a plausible bug if the loop used an `is_none()` guard instead of
    /// unconditional assignment).
    #[test]
    fn duplicate_kind_keys_resolve_to_the_last_one() {
        assert_eq!(
            extract_top_level_kind(r#"{"kind":"document","kind":"meta"}"#).unwrap(),
            Some("meta".to_string())
        );
        // And the reverse order, so this isn't secretly a
        // first-vs-second-position coincidence rather than a genuine
        // last-wins rule.
        assert_eq!(
            extract_top_level_kind(r#"{"kind":"meta","kind":"document"}"#).unwrap(),
            Some("document".to_string())
        );
    }

    /// The same last-wins rule, across *different JSON types* — the case
    /// the pre-[`extract_top_level_raw`] loop got wrong (it typed each
    /// occurrence as it walked, so a non-string first duplicate aborted the
    /// whole parse instead of losing to the later one). Both orders are
    /// asserted so this is a genuine "the surviving occurrence decides"
    /// rule, not a coincidence of which position happens to be a string.
    #[test]
    fn duplicate_kind_keys_of_mixed_json_types_still_resolve_to_the_last_one() {
        assert_eq!(
            extract_top_level_kind(r#"{"kind":5,"kind":"meta"}"#).unwrap(),
            Some("meta".to_string())
        );
        assert!(
            extract_top_level_kind(r#"{"kind":"meta","kind":5}"#).is_err(),
            "a non-string LAST occurrence must still lose the type check"
        );
    }

    /// `max_edge`'s own extraction (`Engine::thumbnail_png`'s one option):
    /// present, absent, and negative — the negative case must come back as
    /// a *value*, not a parse error, because SPEC-05 RN-REQ-8's
    /// "`max_edge` <= 0 is `E_INVALID_ARG`" is the caller's judgement to
    /// make.
    #[test]
    fn extracts_an_integer_option_including_zero_and_negative_values() {
        assert_eq!(
            extract_top_level_integer(r#"{"max_edge":128}"#, "max_edge").unwrap(),
            Some(128)
        );
        assert_eq!(
            extract_top_level_integer(r#"{}"#, "max_edge").unwrap(),
            None
        );
        assert_eq!(
            extract_top_level_integer(r#"{"other":1}"#, "max_edge").unwrap(),
            None
        );
        assert_eq!(
            extract_top_level_integer(r#"{"max_edge":0}"#, "max_edge").unwrap(),
            Some(0)
        );
        assert_eq!(
            extract_top_level_integer(r#"{"max_edge":-7}"#, "max_edge").unwrap(),
            Some(-7)
        );
    }

    /// The non-integer JSON shapes [`skip_value`] would happily walk past
    /// must all be rejected rather than silently truncated or coerced.
    #[test]
    fn rejects_non_integer_json_values_for_an_integer_option() {
        for bad in [
            r#"{"max_edge":1.9}"#,
            r#"{"max_edge":1e3}"#,
            r#"{"max_edge":"256"}"#,
            r#"{"max_edge":true}"#,
            r#"{"max_edge":null}"#,
            r#"{"max_edge":[256]}"#,
            r#"{"max_edge":{"px":256}}"#,
        ] {
            assert!(
                extract_top_level_integer(bad, "max_edge").is_err(),
                "{bad} must not parse as an integer option"
            );
        }
    }

    /// A digit string too large for `i64` must fail loudly, never wrap or
    /// saturate into the render-scale arithmetic.
    #[test]
    fn rejects_an_integer_option_outside_i64() {
        assert!(
            extract_top_level_integer(r#"{"max_edge":99999999999999999999}"#, "max_edge").is_err()
        );
    }

    /// Same last-wins rule for the integer extractor, and the same
    /// forward-compatible tolerance of unrelated neighbouring fields.
    #[test]
    fn integer_option_is_last_wins_and_ignores_unrelated_fields() {
        assert_eq!(
            extract_top_level_integer(r#"{"max_edge":64,"max_edge":256}"#, "max_edge").unwrap(),
            Some(256)
        );
        assert_eq!(
            extract_top_level_integer(
                r#"{"future":{"a":[1,2]},"max_edge":32,"scale":"1.0"}"#,
                "max_edge"
            )
            .unwrap(),
            Some(32)
        );
    }

    #[test]
    fn missing_kind_field_is_ok_none_not_an_error() {
        assert_eq!(extract_top_level_kind(r#"{"other":1}"#).unwrap(), None);
        assert_eq!(extract_top_level_kind(r#"{}"#).unwrap(), None);
    }

    /// A `}` character *inside* a skipped string value must not be
    /// mistaken for the object's own closing brace, and an escaped quote
    /// inside that same string must not be mistaken for the string's own
    /// terminator — the exact "structural character embedded in string
    /// content" trap a naive brace-counting skip (instead of a real
    /// string-aware one) would fall into.
    #[test]
    fn skips_a_string_value_containing_braces_and_an_escaped_quote_without_confusion() {
        let json = r#"{"other":"a \" quote, a } brace, a : colon","kind":"meta"}"#;
        assert_eq!(
            extract_top_level_kind(json).unwrap(),
            Some("meta".to_string())
        );
    }

    /// Same trap, one level of nesting deeper: a `}`/`"` inside a string
    /// value that itself lives inside a nested object value.
    #[test]
    fn skips_a_nested_object_containing_a_string_with_braces_without_confusion() {
        let json = r#"{"filters":{"note":"closes with } then \" a quote"},"kind":"diagnostics"}"#;
        assert_eq!(
            extract_top_level_kind(json).unwrap(),
            Some("diagnostics".to_string())
        );
    }

    #[test]
    fn rejects_a_top_level_value_that_is_not_an_object() {
        assert!(extract_top_level_kind(r#""meta""#).is_err());
        assert!(extract_top_level_kind("42").is_err());
        assert!(extract_top_level_kind("null").is_err());
    }

    #[test]
    fn rejects_an_unterminated_object() {
        assert!(extract_top_level_kind(r#"{"kind":"meta""#).is_err());
    }

    #[test]
    fn rejects_a_kind_value_that_is_not_a_string() {
        assert!(extract_top_level_kind(r#"{"kind":5}"#).is_err());
        assert!(extract_top_level_kind(r#"{"kind":null}"#).is_err());
    }

    #[test]
    fn rejects_trailing_content_after_the_object_closes() {
        assert!(extract_top_level_kind(r#"{"kind":"meta"} garbage"#).is_err());
        assert!(extract_top_level_kind(r#"{"kind":"meta"}{"kind":"fonts"}"#).is_err());
    }

    #[test]
    fn parse_query_kind_maps_a_missing_kind_field_to_e_query() {
        let err = parse_query_kind(r#"{}"#).unwrap_err();
        assert_eq!(err.code(), 11);
        assert_eq!(err.name(), "E_QUERY");
        assert!(err.record().contains("\"supported\":[\"document\""));
    }

    #[test]
    fn parse_query_kind_maps_malformed_json_to_e_query_not_a_panic() {
        let err = parse_query_kind("not json at all").unwrap_err();
        assert_eq!(err.code(), 11);
        assert_eq!(err.name(), "E_QUERY");
    }

    #[test]
    fn unknown_kind_error_names_the_offending_string_and_the_supported_list() {
        let err = unknown_kind_error("bogus");
        assert_eq!(err.code(), 11);
        assert!(err.message().contains("\"bogus\""));
        assert!(err.record().contains("\"supported\":["));
        assert!(err.record().contains("\"meta\""));
    }

    #[test]
    fn not_yet_implemented_error_is_still_e_query_but_a_different_message() {
        let err = not_yet_implemented_error("slide");
        assert_eq!(err.code(), 11);
        assert!(err.message().contains("not yet implemented"));
        assert_ne!(err.message(), unknown_kind_error("slide").message());
    }

    /// API-REQ-28's forward-compatibility rule, applied to an *options*
    /// envelope rather than a query one: an object whose every field this
    /// engine slice ignores must still validate, at any nesting depth and
    /// with every JSON value type present. `{}` in particular is the
    /// envelope [`crate::engine::Engine::verify`]'s own real-fixture tests
    /// pass.
    #[test]
    fn validate_options_object_accepts_empty_and_arbitrary_option_objects() {
        assert!(validate_options_object("{}").is_ok());
        assert!(validate_options_object(r#"{"raster":false}"#).is_ok());
        assert!(validate_options_object(
            r#"{"raster":true,"reference":{"blob_names":["ref1","ref2"]},"tolerances_version":"0.1","checks":["off-slide"],"future":null}"#
        )
        .is_ok());
        // Whitespace (including newlines/tabs) between every token.
        assert!(validate_options_object("  {\n\t\"raster\" : false\r\n}  ").is_ok());
    }

    /// Not-an-object shapes are the caller mistake App. L C.6.4 assigns
    /// `E_INVALID_ARG` — including the empty string, which is the single
    /// most likely accidental argument.
    #[test]
    fn validate_options_object_rejects_values_that_are_not_a_json_object() {
        assert!(validate_options_object("").is_err());
        assert!(validate_options_object("   ").is_err());
        assert!(validate_options_object("null").is_err());
        assert!(validate_options_object("42").is_err());
        assert!(validate_options_object(r#""raster""#).is_err());
        assert!(validate_options_object(r#"[{"raster":false}]"#).is_err());
    }

    /// Structurally broken objects, and the two-top-level-values case a
    /// naive "starts with `{`" check would wave through.
    #[test]
    fn validate_options_object_rejects_truncated_and_doubled_envelopes() {
        assert!(validate_options_object(r#"{"raster":false"#).is_err());
        assert!(validate_options_object(r#"{"raster":}"#).is_err());
        assert!(validate_options_object(r#"{raster:false}"#).is_err());
        assert!(validate_options_object(r#"{"raster":false,}"#).is_err());
        assert!(validate_options_object(r#"{"raster":false} {"raster":true}"#).is_err());
        assert!(validate_options_object(r#"{"raster":false} trailing"#).is_err());
    }

    /// The same string-awareness trap the query-side scanner tests pin: a
    /// `}` living inside a string *value* must not be mistaken for the
    /// envelope's own closing brace (which would make the doubled-envelope
    /// rejection above fire on a perfectly legal single object).
    #[test]
    fn validate_options_object_is_string_aware_not_brace_counting() {
        assert!(
            validate_options_object(r#"{"note":"a } brace and a \" quote","raster":false}"#)
                .is_ok()
        );
    }

    #[test]
    fn supported_kinds_list_matches_spec_text_exactly_in_order() {
        assert_eq!(
            SUPPORTED_KINDS,
            &[
                "document",
                "slide",
                "shape",
                "text",
                "diagnostics",
                "fonts",
                "meta"
            ]
        );
    }

    // -------------------------------------------------------- "shape" kind

    use xenon_model::object_id::ObjectId;
    use xenon_model::tree::{ChildRef, GraphicFrame, GroupShape, Picture, SrcRect};

    fn at() -> ChildRef {
        ChildRef {
            ordinal: 0,
            node: 0,
        }
    }

    fn bare_shape(key: &str, cnvpr_id: u32, name: &str) -> Shape {
        Shape {
            id: ObjectId::from_key(key),
            cnvpr_id,
            name: name.to_string(),
            ph: None,
            sp_pr: None,
            body: None,
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        }
    }

    fn bare_picture(key: &str) -> Picture {
        Picture {
            id: ObjectId::from_key(key),
            cnvpr_id: 9,
            name: "Pic".to_string(),
            ph: None,
            image_rel: None,
            image_link: None,
            src_rect: SrcRect::default(),
            grayscale: false,
            sp_pr: None,
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        }
    }

    fn bare_graphic_frame(key: &str) -> GraphicFrame {
        GraphicFrame {
            id: ObjectId::from_key(key),
            cnvpr_id: 9,
            name: "Frame".to_string(),
            ph: None,
            xfrm: None,
            graphic_ref: None,
            table: None,
            ole_spid: None,
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        }
    }

    fn bare_group(key: &str, children: Vec<ShapeNode>) -> GroupShape {
        GroupShape {
            id: ObjectId::from_key(key),
            cnvpr_id: 9,
            name: "Group".to_string(),
            grp_sp_pr: None,
            children,
            unknown_attrs: vec![],
            unknown: UnknownBag::default(),
            at: at(),
        }
    }

    #[test]
    fn find_shape_by_id_matches_a_top_level_sp() {
        let target = bare_shape("slide#1", 2, "Title 1");
        let target_hex = target.id.to_hex();
        let other = bare_shape("slide#2", 3, "Other");
        let nodes = vec![ShapeNode::Shape(other), ShapeNode::Shape(target)];
        match find_shape_by_id(&nodes, &target_hex) {
            Some(ShapeSearchResult::Shape(s)) => assert_eq!(s.name, "Title 1"),
            _ => panic!("expected a Shape match"),
        }
    }

    /// `p:cxnSp` shares the identical `Shape` struct (see [`ShapeNode`]'s
    /// own doc comment) — a connector must be just as answerable as a
    /// plain `p:sp`.
    #[test]
    fn find_shape_by_id_matches_a_connector() {
        let target = bare_shape("slide#cxn", 5, "Connector 1");
        let target_hex = target.id.to_hex();
        let nodes = vec![ShapeNode::Connector(target)];
        match find_shape_by_id(&nodes, &target_hex) {
            Some(ShapeSearchResult::Shape(s)) => assert_eq!(s.cnvpr_id, 5),
            _ => panic!("expected a Shape match via Connector"),
        }
    }

    #[test]
    fn find_shape_by_id_recurses_into_nested_groups() {
        let target = bare_shape("slide#inner", 7, "Inner");
        let target_hex = target.id.to_hex();
        let inner_group = bare_group("slide#g2", vec![ShapeNode::Shape(target)]);
        let outer_group = bare_group("slide#g1", vec![ShapeNode::Group(inner_group)]);
        let nodes = vec![ShapeNode::Group(outer_group)];
        match find_shape_by_id(&nodes, &target_hex) {
            Some(ShapeSearchResult::Shape(s)) => assert_eq!(s.name, "Inner"),
            _ => panic!("expected the nested Shape to be found"),
        }
    }

    #[test]
    fn find_shape_by_id_reports_unsupported_node_kinds_honestly() {
        let pic = bare_picture("slide#pic");
        let pic_hex = pic.id.to_hex();
        let frame = bare_graphic_frame("slide#frame");
        let frame_hex = frame.id.to_hex();
        let group = bare_group("slide#grp", vec![]);
        let group_hex = group.id.to_hex();
        let nodes = vec![
            ShapeNode::Picture(pic),
            ShapeNode::GraphicFrame(frame),
            ShapeNode::Group(group),
        ];
        assert!(matches!(
            find_shape_by_id(&nodes, &pic_hex),
            Some(ShapeSearchResult::Picture(_))
        ));
        assert!(matches!(
            find_shape_by_id(&nodes, &frame_hex),
            Some(ShapeSearchResult::GraphicFrame(_))
        ));
        assert!(matches!(
            find_shape_by_id(&nodes, &group_hex),
            Some(ShapeSearchResult::Group(_))
        ));
    }

    #[test]
    fn find_shape_by_id_returns_none_when_nothing_matches() {
        let nodes = vec![ShapeNode::Shape(bare_shape("slide#1", 2, "A"))];
        assert!(find_shape_by_id(&nodes, "0000000000000000000000000000000000").is_none());
    }

    #[test]
    fn parse_shape_query_extracts_object_id() {
        assert_eq!(
            parse_shape_query(r#"{"kind":"shape","object_id":"abc123"}"#).unwrap(),
            "abc123"
        );
    }

    #[test]
    fn parse_shape_query_requires_object_id() {
        let err = parse_shape_query(r#"{"kind":"shape"}"#).unwrap_err();
        assert_eq!(err.code(), 11);
        assert_eq!(err.name(), "E_QUERY");
        assert!(err.message().contains("object_id"));
    }

    #[test]
    fn parse_shape_query_rejects_a_non_string_object_id() {
        assert!(parse_shape_query(r#"{"object_id":5}"#).is_err());
    }

    #[test]
    fn unknown_object_error_is_e_unknown_object() {
        let err = unknown_object_error("deadbeef");
        assert_eq!(err.code(), 7);
        assert_eq!(err.name(), "E_UNKNOWN_OBJECT");
        assert!(err.message().contains("deadbeef"));
    }

    fn bag_with_span(xml: &str) -> UnknownBag {
        let mut bag = UnknownBag::default();
        bag.push(xenon_xml::emit::Anchor::AtEnd, xml.as_bytes().to_vec());
        bag
    }

    #[test]
    fn geometry_reads_a_real_prst_geom_with_empty_av_lst() {
        // The exact span xenon-model's own lift captures for
        // `corpus/00_smoke/ascii-text.pptx`'s "TextBox 1" shape.
        let bag = bag_with_span(r#"<a:prstGeom prst="rect"><a:avLst/></a:prstGeom>"#);
        let geom = shape_geometry_from_sp_pr_bag(&bag);
        assert_eq!(geom.kind, "preset");
        assert_eq!(geom.preset.as_deref(), Some("rect"));
        assert!(geom.adjust.is_empty());
    }

    #[test]
    fn geometry_reads_guides_out_of_a_non_empty_av_lst() {
        let bag = bag_with_span(
            r#"<a:prstGeom prst="roundRect"><a:avLst><a:gd name="adj" fmla="val 16667"/></a:avLst></a:prstGeom>"#,
        );
        let geom = shape_geometry_from_sp_pr_bag(&bag);
        assert_eq!(geom.kind, "preset");
        assert_eq!(geom.preset.as_deref(), Some("roundRect"));
        assert_eq!(geom.adjust, vec![("adj".to_string(), 16667)]);
    }

    #[test]
    fn geometry_reads_multiple_guides_in_document_order() {
        let bag = bag_with_span(
            r#"<a:prstGeom prst="chevron"><a:avLst><a:gd name="adj1" fmla="val 100"/><a:gd name="adj2" fmla="val 200"/></a:avLst></a:prstGeom>"#,
        );
        let geom = shape_geometry_from_sp_pr_bag(&bag);
        assert_eq!(
            geom.adjust,
            vec![("adj1".to_string(), 100), ("adj2".to_string(), 200)]
        );
    }

    #[test]
    fn geometry_recognizes_cust_geom() {
        let bag = bag_with_span(r#"<a:custGeom><a:pathLst/></a:custGeom>"#);
        let geom = shape_geometry_from_sp_pr_bag(&bag);
        assert_eq!(geom.kind, "custom");
        assert_eq!(geom.preset, None);
        assert!(geom.adjust.is_empty());
    }

    #[test]
    fn geometry_is_none_when_no_geometry_child_is_present() {
        // The exact state `one-title.pptx`'s "Title 1" shape's own empty
        // `<p:spPr/>` produces: no captured children at all.
        let bag = UnknownBag::default();
        let geom = shape_geometry_from_sp_pr_bag(&bag);
        assert_eq!(geom.kind, "none");
        assert_eq!(geom.preset, None);
        assert!(geom.adjust.is_empty());
    }

    /// A `noFill`/other non-geometry sibling entry in the same bag must
    /// not be mistaken for `prstGeom`/`custGeom`, and the real geometry
    /// entry must still be found regardless of its position among them.
    #[test]
    fn geometry_skips_unrelated_bag_entries() {
        let mut bag = UnknownBag::default();
        bag.push(xenon_xml::emit::Anchor::AtStart, br#"<a:noFill/>"#.to_vec());
        bag.push(
            xenon_xml::emit::Anchor::AtEnd,
            br#"<a:prstGeom prst="ellipse"><a:avLst/></a:prstGeom>"#.to_vec(),
        );
        let geom = shape_geometry_from_sp_pr_bag(&bag);
        assert_eq!(geom.kind, "preset");
        assert_eq!(geom.preset.as_deref(), Some("ellipse"));
    }

    #[test]
    fn xml_local_element_name_strips_the_namespace_prefix() {
        assert_eq!(
            xml_local_element_name(r#"<a:prstGeom prst="rect">"#),
            Some("prstGeom")
        );
        assert_eq!(xml_local_element_name(r#"<a:noFill/>"#), Some("noFill"));
        assert_eq!(xml_local_element_name("not xml"), None);
    }

    #[test]
    fn xml_tag_attr_value_handles_both_quote_styles() {
        assert_eq!(
            xml_tag_attr_value(r#"<a:prstGeom prst="rect">"#, "prst"),
            Some("rect".to_string())
        );
        assert_eq!(
            xml_tag_attr_value(r#"<a:gd name='adj' fmla='val 5'/>"#, "name"),
            Some("adj".to_string())
        );
        assert_eq!(xml_tag_attr_value(r#"<a:prstGeom>"#, "prst"), None);
    }

    #[test]
    fn shape_response_json_reports_null_xfrm_and_z_index_together() {
        let geom = ShapeGeometryView {
            kind: "none",
            preset: None,
            adjust: vec![],
        };
        let fill = ShapeFillView {
            resolved: None,
            provenance: "none".to_string(),
        };
        let json = shape_response_json(
            "abc123",
            2,
            "Orphan",
            false,
            None,
            None,
            None,
            None,
            None,
            None,
            &geom,
            &fill,
            false,
            None,
            &[],
            "/ppt/slides/slide1.xml",
        );
        assert!(json.contains("\"xfrm\":null"));
        assert!(json.contains("\"z_index\":null"));
        assert!(json.contains("\"placeholder\":null"));
    }

    #[test]
    fn shape_response_json_reports_exact_field_shape_for_a_resolved_shape() {
        let geom = ShapeGeometryView {
            kind: "preset",
            preset: Some("rect".to_string()),
            adjust: vec![],
        };
        let fill = ShapeFillView {
            resolved: Some((0xFF, 0xFF, 0xFF, 0xFF)),
            provenance: "theme.fillStyleLst[0]".to_string(),
        };
        let xfrm = ShapeXfrmView {
            off: (838200, 365125),
            ext: (10515600, 1325563),
            rot_60kdeg: 0,
            flip_h: false,
            flip_v: false,
            provenance: "slide",
        };
        let ph = PhRef {
            ph_type: Some("title".to_string()),
            idx: None,
        };
        let diags = vec!["9900aabb00000000000000000000000".to_string()];
        let json = shape_response_json(
            "a3f09c1e5b7d2246889a0c4d1e2f3a4b",
            4,
            "Title 3",
            true,
            Some(&ph),
            Some(&xfrm),
            Some((838200, 365125, 10515600, 1325563)),
            None,
            None,
            None,
            &geom,
            &fill,
            true,
            Some(2),
            &diags,
            "/ppt/slides/slide1.xml",
        );
        assert_eq!(
            json,
            "{\"modelview_version\":\"0.1\",\"kind\":\"shape\",\
             \"object_id\":\"a3f09c1e5b7d2246889a0c4d1e2f3a4b\",\"cnvpr_id\":4,\
             \"name\":\"Title 3\",\"hidden\":true,\"placeholder\":{\"type\":\"title\",\"idx\":null},\
             \"xfrm\":{\"off\":{\"x\":838200,\"y\":365125},\
             \"ext\":{\"cx\":10515600,\"cy\":1325563},\"rot_60kdeg\":0,\
             \"flip_h\":false,\"flip_v\":false,\"provenance\":\"slide\"},\
             \"bounds\":{\"x\":838200,\"y\":365125,\"cx\":10515600,\"cy\":1325563},\"frame\":null,\"placed\":null,\"crop\":null,\
             \"geometry\":{\"kind\":\"preset\",\"preset\":\"rect\",\"adjust\":{}},\
             \"fill\":{\"resolved\":{\"kind\":\"solid\",\"srgb\":\"FFFFFF\",\"alpha\":255},\
             \"provenance\":\"theme.fillStyleLst[0]\"},\"has_text\":true,\"z_index\":2,\
             \"diagnostic_ids\":[\"9900aabb00000000000000000000000\"],\
             \"source\":{\"part\":\"/ppt/slides/slide1.xml\"}}"
        );
    }

    // -------------------------------------------------------- "text" kind

    #[test]
    fn parse_text_query_extracts_object_id() {
        assert_eq!(
            parse_text_query(r#"{"kind":"text","object_id":"abc123"}"#).unwrap(),
            "abc123"
        );
    }

    #[test]
    fn parse_text_query_requires_object_id() {
        let err = parse_text_query(r#"{"kind":"text"}"#).unwrap_err();
        assert_eq!(err.code(), 11);
        assert_eq!(err.name(), "E_QUERY");
        assert!(err.message().contains("\"text\""));
        assert!(err.message().contains("object_id"));
    }

    #[test]
    fn parse_text_query_rejects_a_non_string_object_id() {
        assert!(parse_text_query(r#"{"object_id":5}"#).is_err());
    }

    #[test]
    fn align_kind_wire_str_matches_the_ecma_lexical_space() {
        assert_eq!(align_kind_wire_str(AlignKind::Left), "l");
        assert_eq!(align_kind_wire_str(AlignKind::Center), "ctr");
        assert_eq!(align_kind_wire_str(AlignKind::Right), "r");
        assert_eq!(align_kind_wire_str(AlignKind::Justify), "just");
        assert_eq!(align_kind_wire_str(AlignKind::JustifyLow), "justLow");
        assert_eq!(align_kind_wire_str(AlignKind::Distribute), "dist");
        assert_eq!(align_kind_wire_str(AlignKind::ThaiDistribute), "thaiDist");
    }

    #[test]
    fn text_decoration_wire_str_matches_the_three_way_collapse() {
        assert_eq!(text_decoration_wire_str(TextDecoration::None), "none");
        assert_eq!(text_decoration_wire_str(TextDecoration::Single), "single");
        assert_eq!(text_decoration_wire_str(TextDecoration::Double), "double");
    }

    #[test]
    fn text_response_json_reports_exact_field_shape_for_one_paragraph_one_run() {
        let json = text_response_json(
            "a3f09c1e5b7d2246889a0c4d1e2f3a4b",
            &[TextParagraphView {
                index: 0,
                align: "ctr",
                align_provenance: "master.titleStyle.lvl1".to_string(),
                bullet: TextBulletView::None,
                runs: vec![TextRunView {
                    key: "a3f09c1e5b7d2246889a0c4d1e2f3a4b:p0:r0".to_string(),
                    text: "Quarterly Review".to_string(),
                    sz_centipt: 4400,
                    bold: true,
                    italic: false,
                    underline: "none",
                    strike: "none",
                    color: (0, 0, 0, 255),
                    typeface: Some("Calibri Light".to_string()),
                    highlight: Some((255, 233, 74)),
                }],
            }],
        );
        assert_eq!(
            json,
            "{\"modelview_version\":\"0.1\",\"kind\":\"text\",\
             \"object_id\":\"a3f09c1e5b7d2246889a0c4d1e2f3a4b\",\"paragraphs\":[\
             {\"index\":0,\"props\":{\"align\":\"ctr\",\"provenance\":{\"align\":\"master.titleStyle.lvl1\"}},\
             \"runs\":[{\"key\":\"a3f09c1e5b7d2246889a0c4d1e2f3a4b:p0:r0\",\
             \"text\":\"Quarterly Review\",\"props\":{\"sz_centipt\":4400,\"b\":true,\"i\":false,\
             \"u\":\"none\",\"strike\":\"none\",\
             \"color\":{\"kind\":\"solid\",\"srgb\":\"000000\",\"alpha\":255}},\
             \"typeface\":\"Calibri Light\",\"highlight\":\"FFE94A\"}],\"bullet\":\"none\"}]}"
        );
        assert!(
            !json.contains("\"font\""),
            "font-substitution provenance is out of scope this run and must not be fabricated: {json}"
        );
    }

    #[test]
    fn text_response_json_reports_an_empty_runs_array_for_a_run_less_paragraph() {
        let json = text_response_json(
            "00000000000000000000000000000000",
            &[TextParagraphView {
                index: 0,
                align: "l",
                align_provenance: "default".to_string(),
                runs: vec![],
                bullet: TextBulletView::Char("\u{2022}".to_string()),
            }],
        );
        assert!(json.contains("\"runs\":[]"), "{json}");
        // The bullet is reported in the words `set_paragraph_bullet` takes.
        assert!(
            json.contains("\"runs\":[],\"bullet\":{\"char\":\"\u{2022}\"}}"),
            "{json}"
        );
    }

    #[test]
    fn text_response_json_reports_multiple_paragraphs_in_order() {
        let json = text_response_json(
            "00000000000000000000000000000000",
            &[
                TextParagraphView {
                    index: 0,
                    align: "l",
                    align_provenance: "own".to_string(),
                    runs: vec![],
                    bullet: TextBulletView::None,
                },
                TextParagraphView {
                    index: 1,
                    align: "ctr",
                    align_provenance: "lstStyle".to_string(),
                    runs: vec![],
                    bullet: TextBulletView::AutoNum("arabicPeriod".to_string()),
                },
            ],
        );
        assert!(
            json.contains("\"bullet\":{\"auto_num\":\"arabicPeriod\"}"),
            "{json}"
        );
        let first = json.find("\"index\":0").expect("first paragraph present");
        let second = json.find("\"index\":1").expect("second paragraph present");
        assert!(
            first < second,
            "paragraphs must stay in document order: {json}"
        );
    }
}
