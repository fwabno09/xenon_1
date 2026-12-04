//! The `"text"` kind.

use super::query::{extract_top_level_string, query_error};
use super::MODELVIEW_VERSION;
use crate::error::{json_string, XnError};
use xenon_model::tree::{AlignKind, BulletKind};
use xenon_raster::backend::TextDecoration;

/// Parse the `"text"` query kind's own `object_id` field (App L C.6.2:
/// `text{object_id}`) out of `query_json` — identical grammar and error
/// posture to [`parse_shape_query`](super::shape::parse_shape_query) (a missing/non-string `object_id` is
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
/// fields" posture [`document_response_json`](super::document::document_response_json)'s own doc comment already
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
    /// The view of a bullet as the chain resolved it; none resolved is no
    /// bullet.
    pub(crate) fn of(kind: Option<&BulletKind>) -> Self {
        match kind {
            None | Some(BulletKind::None) => TextBulletView::None,
            Some(BulletKind::Char(c)) => TextBulletView::Char(c.clone()),
            Some(BulletKind::AutoNum { scheme, .. }) => TextBulletView::AutoNum(scheme.clone()),
        }
    }

    /// The bullet in the words `set_paragraph_bullet` takes.
    pub(crate) fn json(&self) -> String {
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
/// [`document_response_json`](super::document::document_response_json)'s own doc comment already names.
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
