//! The `"document"` kind.

use super::query::ListPagination;
use super::MODELVIEW_VERSION;
use crate::error::json_string;
use xenon_model::package::Package;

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
/// clamp semantics exactly ([`diagnostics_response_json`](super::diagnostics::diagnostics_response_json)'s own doc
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
