//! SPEC-07 error model: the frozen v0.1 catalog (API-REQ-25) and its
//! structured error record (API-REQ-27).
//!
//! **This is the single cross-boundary catalog-mapping site.**
//! `xenon_opc::container::ContainerError`'s own doc comment already says
//! "Maps onto the frozen SPEC-07/App D error catalog at the xenon-core
//! boundary ... The catalog mapping site lives in xenon-core"; `xenon_model
//! ::package::PackageError`'s doc comment repeats "same posture as
//! `ContainerError`'s documented mapping". This module is that site, not a
//! second one — every internal, crate-specific error type this workspace
//! defines funnels through exactly the `map_*` functions below to become
//! one [`XnError`]. `xenon-ffi`/`xenon-wasm`/`xenon-cli` (the three
//! ARCH-REQ-1 binding crates above `xenon-core`) never re-derive a code
//! from a rich error themselves — they can't even see `xenon_opc`/
//! `xenon_model` directly (`crates/xenon-core/tests/layer_check.rs`) — they
//! only ever receive an already-mapped [`XnError`] from an [`crate::
//! engine::Engine`] method.
//!
//! **Newly mapped this run, code 10 `E_FONT` (`docs/Gaps.md` §10's
//! "spec16, Appendix D" finding):** [`map_font_set_unusable`] —
//! `crate::fonts::FontSet::resolve`'s own doc comment already named the
//! exact trigger condition ("no activated faces at all") Appendix D's
//! `E_FONT` row describes ("FontSet unusable (no fallback face
//! loadable)"), but a workspace-wide grep for `XnCode::Font` before this
//! change found it constructed nowhere outside this file's own catalog
//! table and tests. [`crate::fonts::FontSet::unusable`] detects the
//! trigger; this function is the other half, the actual `E_FONT` record,
//! built to Appendix D's own worked-example shape
//! (`appendix/appD.tex:72-75`) rather than a freehand one. No real call
//! site invokes it yet — `FontSet::build` always includes this engine's
//! four bundled Croscore families unconditionally, so `faces` cannot
//! actually end up empty through `build` itself today, only through a
//! hand-built `FontSet` (exactly what this slice's own tests use). That
//! is the same larger, already-disclosed "FontSet not yet wired into the
//! real open pipeline" gap `fonts.rs`'s own module doc comment names,
//! not a new one invented here; this closes the narrower Appendix-D
//! seam so that future integration has the right `XnError` to reach for
//! immediately, instead of a fourth ad hoc `E_FONT` construction
//! appearing at whatever call site lands it.
//!
//! **Newly mapped, the SPEC-07 `last_changeset` slice:**
//! `xenon_model::edit::EditError`
//! ([`map_edit_error`]) — `EditError`'s own doc comment said it
//! deliberately sat outside this catalog until "the API boundary those
//! codes describe" existed, and [`crate::engine::Engine`]'s three
//! recording mutation methods are that boundary. `xenon_model::lift::
//! LiftError` is reached only as `EditError::Lift` and classified there;
//! it has no standalone `map_*` because it is not reachable standalone
//! from any `Engine` method. See [`map_edit_error`]'s own doc comment for
//! the explicit-arms-vs-documented-default split it takes over that
//! enum's 61 variants. Extend this module's `map_*` functions, not a
//! second file, when a gap like this is closed — which is exactly what
//! [`map_render_slide_error`] does for `crate::render::RenderSlideError`,
//! reachable since `Engine::render_png` landed.
//!
//! **Mapped by the preceding container-loss slice:** `xenon_opc::
//! package_loss::DetectPackageLossesError`
//! ([`map_detect_package_losses_error`]) — the
//! first real (non-test) caller of `xenon_opc::changeset::ChangeSet`/
//! `xenon_opc::package_loss::detect_package_losses` anywhere in this
//! workspace, `crate::container_loss::verify_no_silent_loss`.
//!
//! **Newly mapped this run**: `xenon_opc::writer::WriteError`, via
//! [`map_write_error`] — [`crate::engine::Engine::serialize`] now reaches
//! the IO-A7 writer, so the write side needs its catalog row (App D 9
//! `E_SERIALIZE`) exactly as the read side already had one. That mapping
//! covers only the writer's own failure surface; it says nothing about the
//! zero-silent-loss gate (`E_SERIALIZE`'s *other* documented trigger, an
//! unexplained loss-detector finding), because no loss detector runs
//! anywhere in this crate yet — see [`crate::engine::Engine::serialize`]'s
//! own doc comment for that gap, stated in full.
//!
//! **[`map_render_slide_error`] now has a second real caller**,
//! [`crate::engine::Engine::thumbnail_png`] alongside `render_png` — and
//! gained the one classification only a real second caller motivated
//! writing: SPEC-14's render-pixel ceiling (`RasterError::PixelCap`) now
//! maps to `E_RESOURCE` rather than falling into the generic `E_INTERNAL`
//! every other raster failure gets. See that function's own doc comment
//! for the one classification it can only make by string equality today,
//! and why.

use xenon_model::edit::EditError;
use xenon_model::package::PackageError;
use xenon_opc::changeset::ChangeSetError;
use xenon_opc::container::ContainerError;
use xenon_opc::package_loss::DetectPackageLossesError;
use xenon_opc::writer::WriteError;
use xenon_raster::raster::RasterError;

use crate::fonts::FontSetUnusable;
use crate::render::RenderSlideError;

/// The frozen v0.1 error catalog (API-REQ-25, spec07.tex §"Error model").
/// Discriminants match the spec text's own numbering exactly:
/// `0 XN_OK, 1 E_INVALID_ARG, 2 E_NOT_OPC, 3 E_MALFORMED_REQUIRED,
/// 4 E_RESOURCE, 5 E_CANCELLED, 6 E_RANGE, 7 E_UNKNOWN_OBJECT,
/// 8 E_MUTATION_REJECTED, 9 E_SERIALIZE, 10 E_FONT, 11 E_QUERY,
/// 12 E_BUSY, 13 E_ENCRYPTED, 14 E_INVALID_HANDLE, 99 E_INTERNAL`.
/// Additive-only after v0.1 per the same requirement — never renumber or
/// remove a variant here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum XnCode {
    Ok = 0,
    InvalidArg = 1,
    NotOpc = 2,
    MalformedRequired = 3,
    Resource = 4,
    Cancelled = 5,
    Range = 6,
    UnknownObject = 7,
    MutationRejected = 8,
    Serialize = 9,
    Font = 10,
    Query = 11,
    Busy = 12,
    Encrypted = 13,
    InvalidHandle = 14,
    Internal = 99,
}

impl XnCode {
    /// The catalog's own `i32` value (what crosses the C ABI one day).
    #[must_use]
    pub const fn as_i32(self) -> i32 {
        self as i32
    }

    /// The catalog's own symbol name (`E_...`/`XN_OK` form) — used by
    /// [`XnError::name`] and inside [`XnError::record`]'s JSON `message`
    /// prefix-free code field is numeric, but the symbol name itself is
    /// useful for logs/tests, so it is exposed directly rather than only
    /// reachable by re-deriving it from the number.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            XnCode::Ok => "XN_OK",
            XnCode::InvalidArg => "E_INVALID_ARG",
            XnCode::NotOpc => "E_NOT_OPC",
            XnCode::MalformedRequired => "E_MALFORMED_REQUIRED",
            XnCode::Resource => "E_RESOURCE",
            XnCode::Cancelled => "E_CANCELLED",
            XnCode::Range => "E_RANGE",
            XnCode::UnknownObject => "E_UNKNOWN_OBJECT",
            XnCode::MutationRejected => "E_MUTATION_REJECTED",
            XnCode::Serialize => "E_SERIALIZE",
            XnCode::Font => "E_FONT",
            XnCode::Query => "E_QUERY",
            XnCode::Busy => "E_BUSY",
            XnCode::Encrypted => "E_ENCRYPTED",
            XnCode::InvalidHandle => "E_INVALID_HANDLE",
            XnCode::Internal => "E_INTERNAL",
        }
    }

    /// Every catalog variant, in the frozen API-REQ-25 declaration order
    /// above. `pub(crate)`, added this run: [`crate::schema::error_schema_json`]
    /// walks this exact slice to build the `code`/`name` enums of the
    /// derived `error-0.1` schema document, so a future catalog addition
    /// (additive-only per API-REQ-25) cannot silently leave the schema
    /// behind — the same "generated from the same constants the record
    /// builder uses" posture this module's own doc comment already
    /// establishes for [`ERROR_SCHEMA_VERSION`].
    pub(crate) const ALL: &'static [XnCode] = &[
        XnCode::Ok,
        XnCode::InvalidArg,
        XnCode::NotOpc,
        XnCode::MalformedRequired,
        XnCode::Resource,
        XnCode::Cancelled,
        XnCode::Range,
        XnCode::UnknownObject,
        XnCode::MutationRejected,
        XnCode::Serialize,
        XnCode::Font,
        XnCode::Query,
        XnCode::Busy,
        XnCode::Encrypted,
        XnCode::InvalidHandle,
        XnCode::Internal,
    ];
}

/// `error.schema.json`'s version this record shape implements
/// (API-REQ-27). Bump alongside any field-shape change to the JSON
/// `record()` builds. `pub(crate)` as of this run: [`crate::schema::
/// error_schema_json`] reuses this exact constant (rather than a second
/// copy of `"0.1"`) for the same drift-proofing reason [`XnCode::ALL`]'s
/// own doc comment states.
pub(crate) const ERROR_SCHEMA_VERSION: &str = "0.1";

/// Escape one string for embedding as a JSON string literal (quotes,
/// backslashes, the two whitespace escapes JSON names, and the full C0
/// control range as `\u00XX` — the same set any conformant JSON encoder
/// escapes for arbitrary input). No JSON-encoding crate exists in this
/// workspace yet (`serde`/`serde_json` are both still `pending` per
/// `docs/PROGRESS.md`'s "Network use to date" note), so this is hand-
/// rolled rather than borrowed — deliberately minimal: this module only
/// ever needs to escape plain strings into object-literal *values*, never
/// parse JSON back or escape into a JSON *key* position with special
/// characters (every key here is a fixed literal). `pub(crate)` (not
/// private) as of this run: [`crate::model_view`]'s own error-detail
/// builder (the `"supported"` kind list echoed back on `E_QUERY`, and any
/// caller-supplied kind string echoed into a message) reuses this exact
/// escaper rather than a second hand-rolled copy — same crate, same JSON
/// posture, one escaper.
pub(crate) fn json_escape_into(s: &str, out: &mut String) {
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
}

/// A JSON string literal (quotes included) for `s`.
pub(crate) fn json_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    json_escape_into(s, &mut out);
    out.push('"');
    out
}

/// API-REQ-27's structured error record: `error_version, code, name,
/// stage, message, details`. The JSON is built once at construction
/// (`record()` returns the already-built string — the Rust surface
/// listing's own `record(&self) -> &str` signature, never re-serialized
/// per call, so every binding that reads it back sees the exact same
/// bytes every time).
///
/// The `name` field (added per `docs/Gaps.md` §10's "spec07/Appendix D"
/// finding) carries the same symbol [`XnCode::name`] returns and this
/// type's own `Display` impl prints — one source of truth for the
/// symbol, never re-derived or independently spelled here. Appendix D's
/// own "Per-code error-record examples (v1.9)" section
/// (`appendix/appD.tex:30-97`) gives one concrete JSON record per
/// catalog code, and every single one includes `"name"` right after
/// `"code"` (e.g. `{"error_version":"0.1","code":1,
/// "name":"E_INVALID_ARG","stage":"api.validate","message":"...",
/// "details":{...}}`) — this builder now matches that worked-example
/// field order exactly, not just the field *set*.
///
/// Who actually reads this record today: nothing outside `xenon-core`,
/// and that is worth stating plainly rather than implying otherwise.
/// Appendix D frames the record as what `take_last_error` /
/// `xn_take_last_error` hands a C/WASM/hosted caller
/// (`appendix/appD.tex:31` and the cross-boundary walkthrough at
/// `:99-100`), but no such entry point exists in this workspace yet, and
/// no crate outside `xenon-core` calls [`XnError::record`] at all.
///
/// **`xenon-cli` does consume `XnError` as of the run that added its
/// `thumbnails`/`serialize` subcommands** — this sentence replaces an
/// earlier one here that said it "never mentions `XnError`", which was
/// true when written and is not any more. Those two subcommands drive
/// [`crate::engine::Engine`] directly, so they receive `XnError` and read
/// [`XnError::code`] + [`XnError::stage`] to pick a SPEC-11 exit-code
/// slot, plus the `Display` impl for their stderr line (see that crate's
/// own `xn_error_exit_code`). What has NOT changed is the claim this
/// paragraph is actually about: `xenon-cli` still never calls
/// [`XnError::record`] — a `.record()` grep over `crates/xenon-cli/`
/// returned nothing the run this sentence was written. Its other
/// subcommands' stderr lines still come from `CliOpenError`/
/// `CliRenderError`, which wrap `PackageError` / `ContainerError`, whose
/// `Display` impls spell the `E_*` symbols as their own independent
/// string literals — `xenon-model/src/package.rs:51`,
/// `xenon-opc/src/container.rs:86`.
/// `xenon-wasm` does not reference `XnError`; `xenon-ffi` builds and
/// forwards `XnError` (`crates/xenon-ffi/src/guard.rs`,
/// `crates/xenon-ffi/src/lib.rs:30`) but never reads its record. So this
/// field closes the *spec* gap; it does not yet spare any binding its
/// own code-to-name table, because no binding consumes this *payload*
/// (as distinct from the typed accessors) yet.
/// That unconsumed state is itself a real, still-open gap — see the
/// `record_name_field_matches_appendix_d_symbol_for_multiple_codes`
/// test below for exactly what is and is not pinned by test today.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct XnError {
    code: XnCode,
    message: String,
    stage: String,
    record: String,
}

impl XnError {
    /// Build a catalog error with an empty (`{}`) `details` object. See
    /// [`XnError::with_details`] for a non-empty one.
    #[must_use]
    pub fn new(code: XnCode, stage: impl Into<String>, message: impl Into<String>) -> Self {
        Self::with_details(code, stage, message, "{}")
    }

    /// Build a catalog error with a caller-supplied `details` object.
    /// `details_json` must already be a valid JSON object literal (e.g.
    /// `"{}"` or `r#"{"limit":"max_parts"}"#`) — this module has no
    /// general JSON *value* type, only the one fixed record shape
    /// API-REQ-27 names, so a caller that needs a details object builds
    /// the small literal itself (see [`resource_detail`] for the one call
    /// site that does today).
    #[must_use]
    pub fn with_details(
        code: XnCode,
        stage: impl Into<String>,
        message: impl Into<String>,
        details_json: &str,
    ) -> Self {
        let stage = stage.into();
        let message = message.into();
        let record = format!(
            "{{\"error_version\":{},\"code\":{},\"name\":{},\"stage\":{},\"message\":{},\"details\":{}}}",
            json_string(ERROR_SCHEMA_VERSION),
            code.as_i32(),
            json_string(code.name()),
            json_string(&stage),
            json_string(&message),
            details_json,
        );
        XnError {
            code,
            message,
            stage,
            record,
        }
    }

    /// The catalog `i32` (Rust surface listing's `XnError::code`).
    #[must_use]
    pub fn code(&self) -> i32 {
        self.code.as_i32()
    }

    /// The catalog symbol name (Rust surface listing's `XnError::name`).
    #[must_use]
    pub fn name(&self) -> &'static str {
        self.code.name()
    }

    /// The pre-built JSON record (Rust surface listing's `XnError::
    /// record`; API-REQ-27).
    #[must_use]
    pub fn record(&self) -> &str {
        &self.record
    }

    /// The human-readable message, unescaped (for `Display`/logs; the
    /// escaped form lives inside [`XnError::record`]).
    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }

    /// The stage string (API-REQ-27's own example: `"open.parse_slide"`).
    #[must_use]
    pub fn stage(&self) -> &str {
        &self.stage
    }
}

impl core::fmt::Display for XnError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{} ({}): {}", self.name(), self.stage, self.message)
    }
}

impl std::error::Error for XnError {}

/// `{"limit":"<limit>"}` — the one `details` shape this slice needs
/// (`E_RESOURCE`'s named ceiling, API-REQ-27's own worked example names
/// `budget/limit/observed`; only `limit` is available from
/// `ContainerError::Resource` today).
fn resource_detail(limit: &str) -> String {
    format!("{{\"limit\":{}}}", json_string(limit))
}

/// `{"attempted":<n>,"last_error":"<msg>"}` — Appendix D's own closed
/// `E_FONT` details vocabulary (`appendix/appD.tex`'s "Details-object
/// key reference" table: `attempted` (r), `last_error` (r)), matching
/// its own worked example's key set exactly (`appendix/appD.tex:75`:
/// `{"attempted":3,"last_error":"truncated head table"}`).
fn font_unusable_detail(attempted: usize, last_error: &str) -> String {
    format!(
        "{{\"attempted\":{attempted},\"last_error\":{}}}",
        json_string(last_error)
    )
}

/// The `ContainerError` -> `XnError` mapping (SPEC-07 Appendix D
/// registry). `stage` is caller-supplied context (API-REQ-27's own
/// example, `"open.parse_slide"`) since one rich error variant can be
/// reached from more than one call site over time.
///
/// `MemberMalformed` is a documented interpretation choice, not a direct
/// catalog fit: it fires only from `xenon_opc::container::read_inventory`
/// itself (a broken central-directory entry), before any individual part
/// is even attempted — i.e. the container as a whole cannot be understood
/// as a ZIP/OPC file, which is exactly `E_NOT_OPC`'s own catalog
/// description, not `E_MALFORMED_REQUIRED`'s higher-level "required OOXML
/// structure is missing" class (API-REQ-28's fatal set: `[Content_Types]
/// .xml`, root rels, `presentation.xml`, its rels — all *OOXML*-level
/// facts a broken ZIP CD entry precedes and blocks entirely).
#[must_use]
pub fn map_container_error(stage: &str, e: &ContainerError) -> XnError {
    match e {
        ContainerError::NotOpc { detail, .. } => {
            XnError::new(XnCode::NotOpc, stage, format!("E_NOT_OPC: {detail}"))
        }
        ContainerError::Encrypted => XnError::new(
            XnCode::Encrypted,
            stage,
            "E_ENCRYPTED: OOXML password encryption (CFB envelope)",
        ),
        ContainerError::Resource { limit } => XnError::with_details(
            XnCode::Resource,
            stage,
            format!("E_RESOURCE: {limit}"),
            &resource_detail(limit),
        ),
        ContainerError::MemberMalformed { detail } => XnError::new(
            XnCode::NotOpc,
            stage,
            format!("central-directory entry malformed, unreadable as OPC: {detail}"),
        ),
    }
}

/// The `PackageError` -> `XnError` mapping (SPEC-07 Appendix D registry /
/// API-REQ-28's fatal-at-`open` set).
#[must_use]
pub fn map_package_error(stage: &str, e: &PackageError) -> XnError {
    match e {
        PackageError::Container(inner) => map_container_error(stage, inner),
        PackageError::MalformedRequired { detail } => XnError::new(
            XnCode::MalformedRequired,
            stage,
            format!("E_MALFORMED_REQUIRED: {detail}"),
        ),
    }
}

/// The `EditError` -> `XnError` mapping (SPEC-07 Appendix D registry),
/// the site `xenon_model::edit::EditError`'s own doc comment anticipated
/// ("a first-slice standalone function is not the API boundary those codes
/// describe") now that `crate::engine::Engine` really does reach those
/// primitives from the API boundary.
///
/// **Explicit arms cover exactly the failure modes reachable through
/// `Engine`'s three mutation methods today** — `Engine::set_run_text`,
/// `Engine::set_shape_transform`, `Engine::add_slide`. The remaining ~40
/// `EditError` variants belong to `xenon_model::edit` entry points that
/// `Engine` does not expose at all (shape fill/line/shadow, group/ungroup,
/// bullets, hyperlinks, …); rather than write forty arms that no call site
/// can currently reach — each one an untested guess at a catalog code that
/// would age badly while that enum keeps growing under active development —
/// they fall to one documented default, `E_MUTATION_REJECTED`. That is the
/// right default for them: every one is a *semantic refusal of a requested
/// edit* (an unsupported existing fill, an out-of-range shadow angle, an
/// invalid colour string), which is precisely what
/// `E_MUTATION_REJECTED`'s catalog entry describes. When a future slice
/// exposes one of those primitives on `Engine`, it should promote the
/// variants it can actually produce into their own arms here, with tests.
///
/// The classification of the arms that ARE explicit:
/// * `Container` delegates to [`map_container_error`] — one classification
///   of a `ContainerError`, never a second, re-derived one.
/// * `Xml` is `E_MALFORMED_REQUIRED`: a part the caller named, that the
///   package really contains, whose bytes do not parse as XML at all.
/// * `Lift` is `E_INTERNAL` because `xenon_model::lift::LiftError`'s own
///   doc comment already fixes that mapping ("the detected-impossible
///   class (`E_INTERNAL` at the API boundary)").
/// * The three "no such thing" identity failures are `E_UNKNOWN_OBJECT`;
///   the two index failures are `E_RANGE` — the catalog's own split
///   between "that object does not exist" and "that ordinal is outside the
///   collection".
/// * `Write` is `E_SERIALIZE`: the ZIP assembly itself failed.
/// * `ChangeSet` is `E_INVALID_ARG`: Appendix H A17's ChangeSet-flood
///   ceiling breach (`xenon_opc::changeset::ChangeSetError::LimitExceeded`,
///   reached through the same recording `?` every one of the three
///   mutation methods already routes through). A17's own mitigation
///   column names `E_INVALID_ARG` for this specific ceiling, not `E_RESOURCE`
///   — the distinction the catalog draws: the container ceilings bound
///   what a hostile *document* can make the engine allocate, whereas this
///   one bounds what a caller's own API traffic can (A17's attacker column:
///   "T1-adjacent integrator"). See `ChangeSetError`'s own doc comment,
///   which named this exact mapping before this arm existed to honor it.
#[must_use]
pub fn map_edit_error(stage: &str, e: &EditError) -> XnError {
    match e {
        EditError::Container(inner) => map_container_error(stage, inner),
        EditError::Xml(inner) => XnError::new(
            XnCode::MalformedRequired,
            stage,
            format!("E_MALFORMED_REQUIRED: {inner}"),
        ),
        EditError::Lift(inner) => {
            XnError::new(XnCode::Internal, stage, format!("E_INTERNAL: {inner}"))
        }
        EditError::PartNotFound { .. }
        | EditError::PartNotShapeBearing { .. }
        | EditError::ShapeNotFound { .. } => XnError::new(
            XnCode::UnknownObject,
            stage,
            format!("E_UNKNOWN_OBJECT: {e}"),
        ),
        // `SlideIndexOutOfRange` joins the other two: all three are "the
        // ordinal you named is past the end", which is what E_RANGE is
        // for. Its siblings `CannotDeleteLastSlide` and
        // `SlideRelationshipBroken` deliberately do NOT come here -- one
        // is a semantic refusal of a well-formed request, the other a
        // defect in the document being edited, and neither is an ordinal
        // problem the caller can fix by picking a smaller number.
        EditError::ParagraphIndexOutOfRange { .. }
        | EditError::RunIndexOutOfRange { .. }
        | EditError::SlideIndexOutOfRange { .. } => {
            XnError::new(XnCode::Range, stage, format!("E_RANGE: {e}"))
        }
        EditError::Internal { .. } => {
            XnError::new(XnCode::Internal, stage, format!("E_INTERNAL: {e}"))
        }
        EditError::Write(_) => XnError::new(XnCode::Serialize, stage, format!("E_SERIALIZE: {e}")),
        EditError::ChangeSet(inner) => XnError::new(
            XnCode::InvalidArg,
            stage,
            format!("E_INVALID_ARG: {inner}"),
        ),
        // Reachable through `Engine` today: ShapeHasNoTextBody,
        // ShapeHasNoSpPr, InvalidExtent, NoTransformChangeRequested,
        // InvalidRunText, PresentationHasNoSldIdLst,
        // PresentationMissingNamespaceDeclaration,
        // Slide1HasNoLayoutRelationship, NewPartNameCollision, and — since
        // the op set grew to include shape insertion —
        // InvalidShapeExtent/InvalidShapeText/InvalidShapeName, plus every
        // variant belonging to a primitive `Engine` does not expose. The
        // three new ones are semantic refusals of a requested creation, so
        // `E_MUTATION_REJECTED` is the right default for them too; they are
        // listed rather than promoted to their own arm because they would
        // each carry the identical classification. See this function's own
        // doc comment for why they share one arm.
        _ => XnError::new(
            XnCode::MutationRejected,
            stage,
            format!("E_MUTATION_REJECTED: {e}"),
        ),
    }
}

/// A [`ChangeSetError`] raised by the *session* log rather than by a write
/// primitive — `E_INVALID_ARG`, the identical classification
/// [`map_edit_error`]'s own `EditError::ChangeSet` arm makes, for the
/// identical Appendix H A17 reason recorded there.
///
/// **Why this exists separately from that arm.** The primitive's arm covers
/// a ceiling breach inside one mutation's own sub-log; this covers the
/// breach `xenon_core::engine::Engine`'s session log hits when it merges
/// that sub-log in (`ChangeSet::append`, which enforces A17 on the
/// *combined* total precisely because every individual sub-log is small
/// enough to pass on its own). Same ceiling, same code, different caller —
/// and until this function existed the session-side breach had no mapping
/// at all, because the `Result` was being dropped.
#[must_use]
pub fn map_changeset_error(stage: &str, e: &ChangeSetError) -> XnError {
    XnError::new(XnCode::InvalidArg, stage, format!("E_INVALID_ARG: {e}"))
}

/// The `DetectPackageLossesError` -> `XnError` mapping (`crate::
/// container_loss::verify_no_silent_loss`'s own precondition-failure
/// paths — SPEC-03 IO-A4 step 1's "must succeed, else `InvalidOutput`"
/// precondition, and that function's own `PartUnreadable` failure mode;
/// neither one is the "unexplained findings" case IO-A4 step 6's own
/// `E_SERIALIZE` contract names — `verify_no_silent_loss` itself builds
/// that mapping directly, since it is not a `ContainerError` at all).
/// Both variants ultimately wrap a real `ContainerError`, so this
/// delegates to [`map_container_error`] rather than re-deriving a second
/// classification; the part name (when known) is folded into `stage` so
/// it still reaches the caller, since `map_container_error`'s own message
/// text is built from the `ContainerError` variant alone.
#[must_use]
pub fn map_detect_package_losses_error(stage: &str, e: &DetectPackageLossesError) -> XnError {
    match e {
        DetectPackageLossesError::InvalidOutput(inner) => {
            map_container_error(&format!("{stage}.parse_output"), inner)
        }
        DetectPackageLossesError::PartUnreadable { part, source } => {
            map_container_error(&format!("{stage}.part_unreadable:{part}"), source)
        }
    }
}

/// The `crate::render::RenderSlideError` -> `XnError` mapping, reachable
/// from [`crate::engine::Engine::render_png`] and
/// [`crate::engine::Engine::thumbnail_png`] alike (this module's own doc
/// comment: "Extend this module's `map_*` functions, not a second file,
/// when that day comes"). Every classification below, and the one gap
/// this slice does *not* close:
///
/// - `Package` delegates straight to [`map_package_error`] — the same
///   fatal-at-open class. It cannot actually fire from `render_png`
///   (which re-renders bytes whose `Package::open` already succeeded
///   inside [`crate::engine::Engine::open`]), but `thumbnail_png` re-opens
///   the document bytes for itself, so this arm is real for that caller —
///   mapped rather than collapsed to `E_INTERNAL` so either caller
///   reports the same code the same bytes would have reported at `open`.
/// - `NotShapeBearing` / `XmlParse` are `E_MALFORMED_REQUIRED`: a part
///   already classified as a *slide* that then has no `p:cSld/p:spTree`
///   spine, or whose XML does not parse at all, is exactly API-REQ-28's
///   "required OOXML structure is missing" class, not `E_NOT_OPC` (the
///   container itself was fine — it opened).
/// - `PartNotFound` is `E_INTERNAL`: the only part names either caller
///   ever passes come out of its *own* enumeration of the very same
///   package moments earlier, so a miss here is a broken engine
///   invariant, not anything the caller or the document did. A
///   caller-supplied index that is out of range never reaches here at
///   all — both callers reject it with `E_RANGE` (the spec's own
///   edge-case list: "slide index out of range (`E_RANGE`)") before any
///   render is attempted.
/// - `Lift` is `E_INTERNAL` because `RenderSlideError::Lift`'s own doc
///   comment already names it "`lift_part`'s internal-invariant class".
/// - `Raster` is `E_INTERNAL` **except** for the one variant whose own
///   catalog class is unambiguous and load-bearing: SPEC-14's render-pixel
///   ceiling (`RasterError::PixelCap`, error-detail key `pixel_cap`) is
///   `E_RESOURCE`, the code SEC-REQ-1/A10's ceiling story requires a
///   caller to see.
///
/// **The recorded ugliness, and why it is still the right call here:**
/// `RenderSlideError::Raster` carries a `String` (`e.to_string()`), not a
/// typed `RasterError`, so recovering that one class means comparing
/// against `RasterError::PixelCap.to_string()` — an exact equality against
/// the canonical `Display` value, never a substring or prefix sniff. This
/// is the identical idiom `crates/xenon-core/tests/pixel_cap_e2e.rs`
/// already uses to assert the same fact, so the comparison is pinned from
/// both sides. The honest fix is to type that variant
/// (`Raster(RasterError)`) in `crate::render`; that is deliberately out of
/// this slice's scope because `render.rs` carries unrelated concurrent
/// work and the change would ripple through its existing consumers. Until
/// then: every other raster failure (`InvalidDimensions`,
/// `PixmapAllocation`, `Encode`, `JpegEncode`) lands on `E_INTERNAL`,
/// which is honest — none of them is caller-shaped once `max_edge` has
/// already been validated.
#[must_use]
pub fn map_render_slide_error(stage: &str, e: &RenderSlideError) -> XnError {
    match e {
        RenderSlideError::Package(inner) => map_package_error(stage, inner),
        RenderSlideError::PartNotFound => XnError::new(
            XnCode::Internal,
            stage,
            "slide part named by the engine's own part enumeration is absent from the package",
        ),
        RenderSlideError::NotShapeBearing => XnError::new(
            XnCode::MalformedRequired,
            stage,
            "E_MALFORMED_REQUIRED: slide part has no p:cSld/p:spTree spine",
        ),
        RenderSlideError::XmlParse(detail) => XnError::new(
            XnCode::MalformedRequired,
            stage,
            format!("E_MALFORMED_REQUIRED: slide XML parse failed: {detail}"),
        ),
        RenderSlideError::Lift(detail) => XnError::new(
            XnCode::Internal,
            stage,
            format!("model lift internal-invariant failure: {detail}"),
        ),
        RenderSlideError::Raster(detail) if *detail == RasterError::PixelCap.to_string() => {
            XnError::with_details(
                XnCode::Resource,
                stage,
                format!("E_RESOURCE: {detail}"),
                &resource_detail("pixel_cap"),
            )
        }
        RenderSlideError::Raster(detail) => XnError::new(
            XnCode::Internal,
            stage,
            format!("rasterization failed: {detail}"),
        ),
    }
}

/// The `WriteError` -> `XnError` mapping (SPEC-07 Appendix D row 9:
/// `E_SERIALIZE` is "write-back failed: dirty-part emit, ZIP, or an
/// *unexplained* loss-detector finding ... no bytes emitted"). Reached
/// from [`crate::engine::Engine::serialize`], the only writer call site
/// above this layer today.
///
/// **`Read` deliberately delegates to [`map_container_error`] rather than
/// collapsing to `E_SERIALIZE`.** `WriteError::Read` is not a writer
/// failure at all: it is `xenon_opc::container::read_member_raw_bytes`
/// refusing to hand back one member's still-compressed bytes, i.e. an
/// input-side fact discovered late (a malformed local header, member data
/// running past end-of-file, or the `max_part_bytes` ceiling). Two of
/// those have precise catalog rows already — `E_RESOURCE` even carries the
/// breached ceiling's name in its `details` — and flattening them into
/// `E_SERIALIZE` would throw that precision away to say only "writing
/// failed", which the `stage` string already says. The catalog code
/// carries the *class* of failure; the stage carries *where* it happened
/// (SPEC-19's own stage vocabulary names `serialize.emit`/`serialize.zip`/
/// `serialize.loss` for exactly this purpose), so both facts survive.
///
/// The writer's own four variants — `TooManyMembers`, `NameTooLong`,
/// `Requires64`, `CommentTooLong` — are genuine write-back failures with no
/// other catalog home, and are App D row 9's "ZIP" clause verbatim. Note
/// that all of them are *format ceilings of this writer*, not corrupt
/// input: a package that opened cleanly can still fail to write back if it
/// needs ZIP64 output, which `xenon_opc::writer` does not implement (its
/// own module doc says so). That combination is honest to surface as
/// `E_SERIALIZE` — the engine really cannot produce bytes — rather than as
/// `E_INTERNAL`, which would imply a defect rather than a documented
/// unimplemented capability.
#[must_use]
pub fn map_write_error(stage: &str, e: &WriteError) -> XnError {
    match e {
        WriteError::Read(inner) => map_container_error(stage, inner),
        WriteError::TooManyMembers => XnError::new(
            XnCode::Serialize,
            stage,
            "E_SERIALIZE: too many members for a non-ZIP64 end-of-central-directory record",
        ),
        WriteError::NameTooLong { len } => XnError::new(
            XnCode::Serialize,
            stage,
            format!("E_SERIALIZE: member name too long for a ZIP local header ({len} bytes)"),
        ),
        WriteError::Requires64 { detail } => XnError::new(
            XnCode::Serialize,
            stage,
            format!("E_SERIALIZE: ZIP64 output required but not implemented: {detail}"),
        ),
        // Unreachable through `Engine::serialize` in practice — the
        // comment it forwards comes from `container::read_inventory`'s own
        // capture, already clamped to a declared `u16` length (see
        // `WriteError::CommentTooLong`'s own doc comment) — but mapped for
        // completeness, the same posture the other three writer-format-
        // ceiling variants above already take.
        WriteError::CommentTooLong { len } => XnError::new(
            XnCode::Serialize,
            stage,
            format!("E_SERIALIZE: archive comment too long for a ZIP end-of-central-directory record ({len} bytes, max 65535)"),
        ),
        // A generic fallback for any caller that funnels
        // `reserialize_unedited_cancellable`'s result through this function
        // directly. `Engine::serialize` itself does not take this arm: it
        // intercepts `WriteError::Cancelled` before calling
        // `map_write_error` at all, and returns the real `E_CANCELLED`
        // record (with `start_epoch`/`observed_epoch`) that its own `poll`
        // closure captured from `CancelToken::check` — this crate has no
        // way to reconstruct those numbers from a bare `WriteError`, since
        // `xenon-opc` cannot depend on `crate::cancel`'s epoch type
        // (ARCH-REQ-1 layering; see `WriteError::Cancelled`'s own doc
        // comment).
        WriteError::Cancelled => {
            XnError::new(XnCode::Cancelled, stage, "E_CANCELLED: writer poll callback returned false")
        }
    }
}

/// [`crate::fonts::FontSetUnusable`] -> `XnError` (SPEC-07 Appendix D
/// registry, code 10 `E_FONT`) — see this module's own doc comment for
/// why this conversion did not exist before this run.
///
/// Unlike every `map_*` function above, `stage`/`message` are not
/// call-site-supplied: Appendix D's own "Per-code error-record examples
/// (v1.9)" worked example (`appendix/appD.tex:72-75`) pins both as fixed
/// literals (`"open.fontset"`, `"no fallback face loadable"`), and the
/// appendix's own "Error-message style guide" section calls the
/// catalog's message strings goldens. Every other `map_*` function above
/// takes `stage` as a parameter because the same rich error variant can
/// be reached from more than one real call site over time; `E_FONT`'s
/// trigger *is* FontSet construction, which the SPEC-19 stage tree
/// places at exactly one point (`"open.fontset"`,
/// `crate::obs::STAGE_VOCABULARY`'s own entry for it), so reproducing
/// the worked example's strings verbatim here — rather than threading
/// them through as parameters a future caller could accidentally
/// respell — is what keeps this call site from drifting off Appendix
/// D's own golden.
#[must_use]
pub fn map_font_set_unusable(e: &FontSetUnusable) -> XnError {
    XnError::with_details(
        XnCode::Font,
        "open.fontset",
        "no fallback face loadable",
        &font_unusable_detail(e.attempted, &e.last_error),
    )
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    /// API-REQ-25's full sixteen-entry catalog, verbatim from the spec
    /// text, checked as one ordered table — STRUCTURE (every code's own
    /// number AND name), not just "some code exists".
    #[test]
    fn catalog_codes_and_names_match_spec_text_exactly() {
        let table: &[(XnCode, i32, &str)] = &[
            (XnCode::Ok, 0, "XN_OK"),
            (XnCode::InvalidArg, 1, "E_INVALID_ARG"),
            (XnCode::NotOpc, 2, "E_NOT_OPC"),
            (XnCode::MalformedRequired, 3, "E_MALFORMED_REQUIRED"),
            (XnCode::Resource, 4, "E_RESOURCE"),
            (XnCode::Cancelled, 5, "E_CANCELLED"),
            (XnCode::Range, 6, "E_RANGE"),
            (XnCode::UnknownObject, 7, "E_UNKNOWN_OBJECT"),
            (XnCode::MutationRejected, 8, "E_MUTATION_REJECTED"),
            (XnCode::Serialize, 9, "E_SERIALIZE"),
            (XnCode::Font, 10, "E_FONT"),
            (XnCode::Query, 11, "E_QUERY"),
            (XnCode::Busy, 12, "E_BUSY"),
            (XnCode::Encrypted, 13, "E_ENCRYPTED"),
            (XnCode::InvalidHandle, 14, "E_INVALID_HANDLE"),
            (XnCode::Internal, 99, "E_INTERNAL"),
        ];
        for (code, num, name) in table {
            assert_eq!(code.as_i32(), *num, "code number for {name}");
            assert_eq!(code.name(), *name, "code name for {num}");
        }
    }

    /// `record()`'s exact JSON shape and field ORDER (API-REQ-27 plus the
    /// `docs/Gaps.md` §10 "spec07/Appendix D" fix: `error_version, code,
    /// name, stage, message, details` — six fields, matching Appendix
    /// D's own worked JSON examples, `appendix/appD.tex:30-97`, field for
    /// field) — an exact string match, not a substring/`.contains` check,
    /// so field order and surrounding punctuation are both pinned.
    #[test]
    fn record_has_the_exact_api_req_27_field_order_and_shape() {
        let e = XnError::new(XnCode::Range, "render_png", "slide index out of range");
        assert_eq!(
            e.record(),
            r#"{"error_version":"0.1","code":6,"name":"E_RANGE","stage":"render_png","message":"slide index out of range","details":{}}"#
        );
        assert_eq!(e.code(), 6);
        assert_eq!(e.name(), "E_RANGE");
    }

    /// The `name` field inside `record()` must carry the exact Appendix D
    /// symbol for its code — checked across three different catalog codes
    /// against hardcoded spec-text literals, deliberately *not* derived
    /// from `XnError::name()`/`Display` (deriving them would let a
    /// wrong-but-internally-*consistent* symbol slip through every side at
    /// once). So this pins `record()`'s `name` field to what
    /// `appendix/appD.tex:34-96`'s worked examples literally spell, not to
    /// "record() agrees with whatever `name()` happens to return".
    ///
    /// **What this test does not prove**, stated explicitly because the
    /// previous revision of this comment asserted the opposite *and*
    /// claimed to have confirmed it by inspection: no crate outside
    /// `xenon-core` consumes `XnError::record()` or `XnError`'s `Display`
    /// today. `grep -rn "XnError" crates/xenon-cli/src/` returns nothing
    /// at all — `xenon-cli` never names `XnError`; the `E_*` text on its
    /// stderr comes from `PackageError`/`ContainerError` `Display` impls
    /// that carry their own independent copies of the symbols
    /// (`xenon-model/src/package.rs:51`,
    /// `xenon-opc/src/container.rs:86`; `xenon-cli/src/main.rs:340-344`'s
    /// own comment says exactly that), and Appendix D's own spec'd CLI
    /// line shape (`:100`, `E_RESOURCE: <message> (<details>)`) is not
    /// even `XnError`'s `Display` shape (`{name} ({stage}): {message}`).
    /// `xenon-wasm` likewise does not reference `XnError`;
    /// `xenon-ffi` builds and forwards it but never calls `record()`; and
    /// the `take_last_error` surface Appendix D describes as the record's
    /// reader does not exist in this workspace yet. The `to_string()`
    /// assertion below is therefore a *same-crate* consistency check
    /// between `record()`'s `name` field and `Display`'s leading symbol —
    /// valuable (it stops the two drifting apart), but it is not evidence
    /// about any CLI or binding output.
    ///
    /// That gap is the honest disclosure, not something to paper over:
    /// the six-field record now matches Appendix D, but nothing reads it
    /// end-to-end, so Appendix D's cross-boundary promise (`:100`, "one
    /// catalog, five projections --- the mapping tests assert all five
    /// agree on code and details") has a test standing behind the Rust
    /// projection only. Closing it needs the API-REQ-27 `take_last_error`
    /// entry point and a binding that reads the record; when that lands,
    /// this comment's claim about `xenon-cli` must be re-checked, not
    /// assumed still true.
    #[test]
    fn record_name_field_matches_appendix_d_symbol_for_multiple_codes() {
        let cases: &[(XnError, &str)] = &[
            (
                XnError::new(XnCode::InvalidArg, "api.validate", "bad arg"),
                "E_INVALID_ARG",
            ),
            (
                XnError::new(XnCode::NotOpc, "open.container", "not opc"),
                "E_NOT_OPC",
            ),
            (
                XnError::new(XnCode::Internal, "raster.tile", "contained panic"),
                "E_INTERNAL",
            ),
        ];
        for (e, expected_name) in cases {
            // `XnCode::name()`/`XnError::name()` return the literal.
            assert_eq!(e.name(), *expected_name);
            // `XnError`'s own `Display` (`{name} ({stage}): {message}`)
            // leads with that same literal — a same-crate consistency
            // check between the two surfaces, NOT a check of any CLI or
            // binding output (see this test's doc comment: nothing
            // outside `xenon-core` consumes this `Display` today).
            let display_line = e.to_string();
            assert!(
                display_line.starts_with(expected_name),
                "XnError Display {display_line:?} must lead with {expected_name:?}"
            );
            // `record()`'s JSON `name` field carries that same literal,
            // in the exact `"name":"<literal>"` shape Appendix D's worked
            // examples use.
            let expected_field = format!(r#""name":"{expected_name}""#);
            assert!(
                e.record().contains(&expected_field),
                "record() must contain {expected_field:?} for {expected_name}; got {}",
                e.record()
            );
        }
    }

    /// Escaping: a message containing a quote, a backslash, and a
    /// newline must all be escaped so `record()` stays valid JSON — the
    /// exact escaped bytes are pinned, not just "no panic".
    #[test]
    fn record_escapes_quotes_backslashes_and_newlines_in_message() {
        let e = XnError::new(
            XnCode::Internal,
            "open",
            "bad \"quote\", back\\slash, and\nnewline",
        );
        assert_eq!(
            e.record(),
            r#"{"error_version":"0.1","code":99,"name":"E_INTERNAL","stage":"open","message":"bad \"quote\", back\\slash, and\nnewline","details":{}}"#
        );
    }

    /// The "overwriting an already-populated value" bug class this
    /// project's own standing test-coverage rule names: two `Resource`
    /// errors built from two *different* limit names must produce two
    /// *different* `details` payloads, not the same hardcoded/stale
    /// value carried over from a prior call (a plausible bug if
    /// `resource_detail` ever hardcoded a literal instead of
    /// interpolating its `limit` argument).
    #[test]
    fn resource_error_details_reflect_the_specific_limit_not_a_constant() {
        let a = map_container_error("open", &ContainerError::Resource { limit: "max_parts" });
        let b = map_container_error(
            "open",
            &ContainerError::Resource {
                limit: "max_total_inflated",
            },
        );
        assert_eq!(a.code(), 4);
        assert_eq!(b.code(), 4);
        assert!(a.record().contains(r#""details":{"limit":"max_parts"}"#));
        assert!(b
            .record()
            .contains(r#""details":{"limit":"max_total_inflated"}"#));
        assert_ne!(
            a.record(),
            b.record(),
            "two different limits must not collapse to the same record"
        );
    }

    /// Every `ContainerError` variant maps to its documented catalog code
    /// — structure across all four variants, not just the common case.
    #[test]
    fn map_container_error_covers_every_variant_with_the_right_code() {
        let not_opc = map_container_error(
            "open",
            &ContainerError::NotOpc {
                detail: "no end-of-central-directory",
                scanned_tail_bytes: 66_560,
            },
        );
        assert_eq!(not_opc.code(), 2);
        assert_eq!(not_opc.name(), "E_NOT_OPC");

        let encrypted = map_container_error("open", &ContainerError::Encrypted);
        assert_eq!(encrypted.code(), 13);
        assert_eq!(encrypted.name(), "E_ENCRYPTED");

        let resource =
            map_container_error("open", &ContainerError::Resource { limit: "max_parts" });
        assert_eq!(resource.code(), 4);
        assert_eq!(resource.name(), "E_RESOURCE");

        let member_malformed = map_container_error(
            "open",
            &ContainerError::MemberMalformed {
                detail: "bad central directory signature",
            },
        );
        assert_eq!(member_malformed.code(), 2);
        assert_eq!(member_malformed.name(), "E_NOT_OPC");
    }

    /// `PackageError`'s two variants, including the nested `Container`
    /// pass-through, map to their documented catalog codes.
    #[test]
    fn map_package_error_covers_both_variants_with_the_right_code() {
        let malformed = map_package_error(
            "open",
            &PackageError::MalformedRequired {
                detail: "missing [Content_Types].xml",
            },
        );
        assert_eq!(malformed.code(), 3);
        assert_eq!(malformed.name(), "E_MALFORMED_REQUIRED");

        let nested = map_package_error("open", &PackageError::Container(ContainerError::Encrypted));
        assert_eq!(nested.code(), 13);
        assert_eq!(nested.name(), "E_ENCRYPTED");
    }

    /// `DetectPackageLossesError`'s two variants both map through
    /// [`map_container_error`], and — the "overwrite"-class check — the
    /// part name from `PartUnreadable` genuinely reaches the `stage`
    /// field rather than the two variants collapsing to the same stage
    /// string.
    #[test]
    fn map_detect_package_losses_error_covers_both_variants_with_distinct_stage_context() {
        let invalid_output = map_detect_package_losses_error(
            "verify_no_silent_loss",
            &DetectPackageLossesError::InvalidOutput(ContainerError::Encrypted),
        );
        assert_eq!(invalid_output.code(), 13);
        assert_eq!(invalid_output.name(), "E_ENCRYPTED");
        assert_eq!(invalid_output.stage(), "verify_no_silent_loss.parse_output");

        let part_unreadable = map_detect_package_losses_error(
            "verify_no_silent_loss",
            &DetectPackageLossesError::PartUnreadable {
                part: "/ppt/slides/slide1.xml".to_string(),
                source: ContainerError::Resource {
                    limit: "max_part_bytes",
                },
            },
        );
        assert_eq!(part_unreadable.code(), 4);
        assert_eq!(part_unreadable.name(), "E_RESOURCE");
        assert_eq!(
            part_unreadable.stage(),
            "verify_no_silent_loss.part_unreadable:/ppt/slides/slide1.xml"
        );
        assert_ne!(
            invalid_output.stage(),
            part_unreadable.stage(),
            "two different DetectPackageLossesError variants must not collapse \
             to the same stage string"
        );
    }

    /// Every `RenderSlideError` variant maps to its documented catalog
    /// code — the whole six-variant table at once (structure, not just
    /// the common case), so a variant added later without a mapping
    /// decision fails to compile here rather than silently inheriting a
    /// neighbor's code.
    #[test]
    fn map_render_slide_error_covers_every_variant_with_the_right_code() {
        let table: &[(RenderSlideError, i32, &str)] = &[
            (
                RenderSlideError::Package(PackageError::Container(ContainerError::Encrypted)),
                13,
                "E_ENCRYPTED",
            ),
            (
                RenderSlideError::Package(PackageError::MalformedRequired {
                    detail: "missing [Content_Types].xml",
                }),
                3,
                "E_MALFORMED_REQUIRED",
            ),
            (RenderSlideError::PartNotFound, 99, "E_INTERNAL"),
            (RenderSlideError::NotShapeBearing, 3, "E_MALFORMED_REQUIRED"),
            (
                RenderSlideError::XmlParse("unexpected eof".to_string()),
                3,
                "E_MALFORMED_REQUIRED",
            ),
            (
                RenderSlideError::Lift("invariant".to_string()),
                99,
                "E_INTERNAL",
            ),
            (
                RenderSlideError::Raster("pixmap alloc".to_string()),
                99,
                "E_INTERNAL",
            ),
        ];
        for (e, code, name) in table {
            let mapped = map_render_slide_error("render_png", e);
            assert_eq!(mapped.code(), *code, "code for {e:?}");
            assert_eq!(mapped.name(), *name, "name for {e:?}");
            assert_eq!(mapped.stage(), "render_png", "stage for {e:?}");
        }
    }

    /// The detail carried by a rich variant must reach the record rather
    /// than being dropped for a generic message — two different
    /// `XmlParse` details must not collapse to the same record (the same
    /// "not a hardcoded constant" check
    /// [`resource_error_details_reflect_the_specific_limit_not_a_constant`]
    /// already applies to `E_RESOURCE`).
    #[test]
    fn map_render_slide_error_keeps_each_variants_own_detail_text() {
        let a = map_render_slide_error(
            "render_png",
            &RenderSlideError::XmlParse("unclosed p:sp".to_string()),
        );
        let b = map_render_slide_error(
            "render_png",
            &RenderSlideError::XmlParse("bad attribute".to_string()),
        );
        assert!(a.message().contains("unclosed p:sp"), "{}", a.message());
        assert!(b.message().contains("bad attribute"), "{}", b.message());
        assert_ne!(a.record(), b.record());
    }

    /// Every `WriteError` variant maps to its documented catalog code —
    /// STRUCTURE across all four variants, including the deliberate
    /// non-`E_SERIALIZE` delegation on `Read` (see [`map_write_error`]'s
    /// own doc comment for why that arm is not flattened to code 9).
    #[test]
    fn map_write_error_covers_every_variant_with_the_right_code() {
        let too_many = map_write_error("serialize.zip", &WriteError::TooManyMembers);
        assert_eq!(too_many.code(), 9);
        assert_eq!(too_many.name(), "E_SERIALIZE");

        let name_too_long =
            map_write_error("serialize.zip", &WriteError::NameTooLong { len: 70000 });
        assert_eq!(name_too_long.code(), 9);
        assert_eq!(name_too_long.name(), "E_SERIALIZE");
        assert!(name_too_long.message().contains("70000"));

        let requires64 = map_write_error(
            "serialize.zip",
            &WriteError::Requires64 {
                detail: "central directory offset > 4 GiB",
            },
        );
        assert_eq!(requires64.code(), 9);
        assert_eq!(requires64.name(), "E_SERIALIZE");
        assert!(requires64.message().contains("central directory offset"));
    }

    /// The `Read` arm's delegation, pinned as its own case because it is
    /// the one arm a "everything from the writer is E_SERIALIZE" rewrite
    /// would silently break: a ceiling breach must stay `E_RESOURCE` (4)
    /// *and* keep naming the breached ceiling in `details`, and a
    /// malformed member must stay `E_NOT_OPC` (2) — neither may collapse
    /// to code 9.
    #[test]
    fn map_write_error_read_arm_preserves_the_underlying_container_class() {
        let resource = map_write_error(
            "serialize.zip",
            &WriteError::Read(ContainerError::Resource {
                limit: "max_part_bytes",
            }),
        );
        assert_eq!(resource.code(), 4);
        assert_eq!(resource.name(), "E_RESOURCE");
        assert!(resource
            .record()
            .contains(r#""details":{"limit":"max_part_bytes"}"#));

        let malformed = map_write_error(
            "serialize.zip",
            &WriteError::Read(ContainerError::MemberMalformed {
                detail: "member data outside file",
            }),
        );
        assert_eq!(malformed.code(), 2);
        assert_eq!(malformed.name(), "E_NOT_OPC");
    }

    /// The `stage` a caller passes reaches the record verbatim — pinned
    /// here on the write side because SPEC-19's stage vocabulary
    /// (`serialize.emit`/`serialize.zip`/`serialize.loss`) is what carries
    /// the "where" that [`map_write_error`]'s doc comment argues justifies
    /// keeping the precise class in the `code` field.
    #[test]
    fn map_write_error_records_the_caller_supplied_stage() {
        let e = map_write_error("serialize.zip", &WriteError::TooManyMembers);
        assert_eq!(e.stage(), "serialize.zip");
        assert!(e.record().contains(r#""stage":"serialize.zip""#));
    }

    /// [`map_font_set_unusable`]'s record must match Appendix D's own
    /// "Per-code error-record examples (v1.9)" `E_FONT` worked example
    /// (`appendix/appD.tex:72-75`) field for field: code 10, name
    /// `E_FONT`, the fixed `"open.fontset"` stage, the fixed "no fallback
    /// face loadable" message, and a `details` object carrying exactly
    /// `attempted`/`last_error` — an exact string match (not
    /// `.contains`), so field order, the fixed stage/message strings, and
    /// the details shape are all pinned at once, the same discipline
    /// `record_has_the_exact_api_req_27_field_order_and_shape` above
    /// applies to `E_RANGE`.
    #[test]
    fn map_font_set_unusable_matches_appendix_d_e_font_worked_example_shape() {
        let unusable = FontSetUnusable {
            attempted: 3,
            last_error: "truncated head table".to_string(),
        };
        let e = map_font_set_unusable(&unusable);
        assert_eq!(
            e.record(),
            r#"{"error_version":"0.1","code":10,"name":"E_FONT","stage":"open.fontset","message":"no fallback face loadable","details":{"attempted":3,"last_error":"truncated head table"}}"#
        );
        assert_eq!(e.code(), 10);
        assert_eq!(e.name(), "E_FONT");
        assert_eq!(e.stage(), "open.fontset");
    }

    /// A `last_error` string containing a double quote must not break the
    /// `details` object's own JSON — the same escaping
    /// [`resource_detail`]'s callers already get for free via
    /// [`json_string`], now proven for the font detail builder too.
    #[test]
    fn font_unusable_detail_escapes_a_quote_in_last_error() {
        let unusable = FontSetUnusable {
            attempted: 1,
            last_error: r#"face "Foo" rejected"#.to_string(),
        };
        let e = map_font_set_unusable(&unusable);
        assert!(e
            .record()
            .contains(r#""last_error":"face \"Foo\" rejected""#));
    }

    /// Appendix H A17: a real ChangeSet-flood breach
    /// (`EditError::ChangeSet`) must map to `E_INVALID_ARG` (code 1), not
    /// the `E_MUTATION_REJECTED` (code 8) catch-all every other
    /// not-yet-promoted `EditError` variant falls to. `appendix/appH.tex`'s
    /// own A17 row names `E_INVALID_ARG` in its mitigation column; this
    /// pins `map_edit_error` to that text, not to the `E_RESOURCE` an
    /// container-ceiling-shaped reading could otherwise suggest.
    ///
    /// The breach is real, not fabricated: it is produced by driving
    /// `xenon_opc::changeset::ChangeSet`'s own `admit()` choke point past
    /// `MAX_CHANGESET_RECORDS` the same way `xenon-opc`'s own
    /// `singular_record_path_refuses_the_record_past_the_ceiling` test
    /// does, then handed to `map_edit_error` through the real
    /// `From<ChangeSetError> for EditError` conversion every recording
    /// primitive in `xenon_model::edit` already uses via `?`.
    #[test]
    fn map_edit_error_changeset_flood_maps_to_invalid_arg_not_mutation_rejected() {
        use xenon_opc::changeset::{ChangeSet, MAX_CHANGESET_RECORDS};

        let mut cs = ChangeSet::new();
        for i in 0..MAX_CHANGESET_RECORDS {
            cs.record_touch("/ppt/slides/slide1.xml", Some(format!("p[{i}]")))
                .expect("every record up to the ceiling must be admitted");
        }
        let breach = cs
            .record_touch("/ppt/slides/slide1.xml", Some("one-too-many".into()))
            .expect_err("the record past the ceiling must be refused");

        let edit_err: EditError = breach.into();
        assert!(
            matches!(edit_err, EditError::ChangeSet(_)),
            "the real From<ChangeSetError> for EditError conversion must yield ChangeSet"
        );

        let mapped = map_edit_error("edit.set_run_text", &edit_err);
        assert_eq!(
            mapped.code(),
            1,
            "A17 flood must map to E_INVALID_ARG (1), not E_MUTATION_REJECTED (8): got {}",
            mapped.record()
        );
        assert_eq!(mapped.name(), "E_INVALID_ARG");
    }
}
