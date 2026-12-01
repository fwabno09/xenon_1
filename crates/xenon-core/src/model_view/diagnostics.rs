//! The `"diagnostics"` kind.

use super::query::{
    extract_top_level_integer, extract_top_level_string, parse_list_pagination, query_error,
};
use super::MODELVIEW_VERSION;
use crate::error::XnError;
use xenon_verify::diagnostic::{Diagnostic, DiagnosticClass, Severity};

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
