//! `xenon_core::bundle`: SPEC-19 OBS-REQ-6/7/8 (Render trace & debug
//! bundles) -- a first, deliberately narrow create/reproduce slice, round 2
//! of this spec's implementation.
//!
//! **What this slice lands.** [`build_render_debug_bundle`] captures one
//! `xenon render`-shaped invocation (deck bytes, the same `--slide`/
//! `--scale`/`--format` options `xenon-cli`'s own `render` subcommand
//! accepts, per [`crate::render::render_slide_by_index`]) into a real ZIP
//! archive following the v1.9 EXPANSION's own "Failure bundle (normative
//! layout)" section, minus the two members that section itself marks
//! conditional on features this workspace does not have yet:
//!
//! ```text
//! manifest.json      # bundle-0.1: versions, platform, trace, op, options
//!                    # (paths never appear -- only a content-free
//!                    # SHA-256 fingerprint of the input), the outcome
//! log.ndjson         # this operation's own structured log (one real
//!                    # OBS-REQ-3 line, captured via a scoped subscriber
//!                    # independent of the ambient XENON_LOG setting)
//! stage_trace.json   # OBS-REQ-6 render trace: the timed stage timeline
//!                    # of this exact captured render (render op only)
//! repro.sh           # exact CLI invocation to replay ($INPUT/$OUT
//!                    # templated -- OBS-REQ-2: no real filesystem paths
//!                    # ever land in a bundle)
//! input/deck.pptx    # ABSENT by default; present only when the caller
//!                    # passes `include_input: true` (OBS-REQ-7)
//! ```
//!
//! [`reproduce_render_debug_bundle`] is the OBS-REQ-8 half: given bundle
//! bytes (plus the original deck bytes, either bundled or re-supplied by
//! the caller), it re-runs the exact recorded operation and reports
//! whether the fresh outcome is [`ReproOutcome::Identical`] to the one the
//! bundle recorded, or [`ReproOutcome::Diverged`] (with both outcomes
//! attached, DET-REQ-4's own "divergence section" in miniature). This is
//! the "create bundle -> reproduce -> identical outcome" round trip
//! OBS-REQ-8 and the v1.9 EXPANSION's "Failure bundle" section both name
//! as the acceptance test.
//!
//! **Round 3 of this spec's implementation adds the `verify` op and its
//! `report.json` member.** `crate::verify::verify_document` (`xenon-core`'s
//! real, already-shipped SPEC-06 `verify()` entry point) now has a bundle
//! counterpart: [`build_verify_debug_bundle`] runs it and writes the exact
//! [`xenon_verify::report::Report::to_json_string`] bytes into `report.json`
//! -- not a fabricated stand-in, the literal output of the same function
//! `xenon-core`'s own `verify_document` tests already exercise against real
//! corpus fixtures. Following the layout comment's own conditionality
//! (`report.json # if produced (may be absent)`), the member is present iff
//! `verify_document` itself returned `Ok` -- a captured `Err` (garbage
//! bytes, not-OPC, etc.) has no `Report` to write, so `report.json` is
//! legitimately absent from that bundle, the same honest-absence posture
//! `input/` already has. [`reproduce_verify_debug_bundle`] is the matching
//! OBS-REQ-8 half, and [`reproduce_debug_bundle`] is the op-dispatching
//! entry point `xenon-cli`'s own `repro` subcommand calls -- it reads the
//! bundle's own recorded `manifest.json` `"op"` field and routes to
//! whichever of [`reproduce_render_debug_bundle`]/
//! [`reproduce_verify_debug_bundle`] actually applies, so one CLI command
//! keeps working across both bundle shapes.
//!
//! **Round 4 of this spec's implementation lands `stage_trace.json`** --
//! the member every earlier round of this doc comment honestly disclosed
//! as permanently absent ("this workspace still has no OBS-REQ-6
//! render-trace capture to produce it"). [`crate::trace`] is that capture:
//! [`crate::render::render_slide_by_index_traced`] records one timed entry
//! per real pipeline phase (`api.validate`, `open.container`, `open.rels`,
//! `api.resolve`, `layout.resolve`, `scene.build`, `layout.shape`,
//! `layout.geom`, `raster.tile`), every stage name taken verbatim from
//! SPEC-19's own Stage tree table, and [`build_render_debug_bundle`]
//! serializes the result into this member. Read [`crate::trace`]'s own
//! module doc comment for what the trace deliberately does *not* measure
//! (no `raster.encode` split, no per-slide fan-out, no `--debug-trace` CLI
//! flag).
//!
//! **Determinism.** The trace is the first bundle member whose *content*
//! carries wall-clock durations in a structured place tooling might be
//! tempted to compare, so, per SPEC-19's own render-trace rule ("timing
//! fields are excluded from any hash and marked `nondeterministic:true` in
//! the schema"): each entry's duration lives in its own `"timing"`
//! sub-object carrying that literal marker, and the document's
//! `structure_sha256` covers stage names/order/counters *only*. Nothing in
//! this module byte-compares bundle ZIPs in the first place --
//! [`reproduce_render_debug_bundle`] compares [`BundleOutcome`] (a SHA-256
//! of the *rendered output bytes*), which the trace cannot influence
//! because [`crate::trace::StageTrace`] only observes. `log.ndjson` has
//! carried a wall-clock `ts` and a `dur_us` since round 1 under exactly
//! this arrangement; `stage_trace.json` inherits it rather than inventing
//! a second posture.
//!
//! `build_verify_debug_bundle` gains no `stage_trace.json`: a verify op
//! runs no render, so the member is legitimately absent there, the same
//! honest-absence posture `report.json` and `input/` already have.
//!
//! **Round 5 adds the "Bundle privacy audit" mechanical check.** SPEC-19's
//! v1.9 EXPANSION, "Bundle privacy audit (the release-time check)": "build
//! bundles from the red-fixture set (hostile names, script-bearing text,
//! PII-shaped strings in decks) with default flags -> scan every bundle
//! file against the content-detector battery... then rebuild with
//! `--bundle-include-input` and assert the input appears only under
//! `input/` (consent's scope is a directory, verified)." That mechanical
//! audit -- previously only a described process, not an executable check
//! anywhere in this workspace -- now exists as
//! `crates/xenon-core/tests/bundle_privacy_audit.rs`, run against a real
//! red fixture (`corpus/00_smoke/priv-audit-sentinel.pptx`, whose own
//! manifest.json documents the three fabricated sentinel substrings it
//! embeds) through both [`build_render_debug_bundle`] and
//! [`build_verify_debug_bundle`]: with default flags, every decompressed
//! bundle member (including the round-4 `stage_trace.json`) is scanned and
//! must contain none of the sentinels; with `include_input: true`, every
//! sentinel must be found (a vacuous "clean" scan is itself a failure) and
//! confined to `input/deck.pptx` alone.
//!
//! **What this slice deliberately does NOT land** (scope, stated honestly
//! rather than silently implied complete -- same posture `crate::obs`'s
//! own module doc comment already established for round 1):
//! - The render op's own `manifest.json` `outcome` still records a SHA-256
//!   fingerprint of the rendered bytes rather than a `report.json`-shaped
//!   artifact -- rendering has no `Report` to produce, so this is not a gap
//!   this round closes, just a reminder the two ops' outcome shapes
//!   legitimately differ.
//! - No standalone `xenon verify` CLI subcommand exists (only `xenon
//!   debug-bundle FILE --op verify` does, via `verify_document` directly) --
//!   [`verify_repro_sh`]'s own doc comment records this; the `report.json #
//!   if produced` layout line in spec19.tex's own worked `repro.sh` example
//!   names a command this workspace cannot literally run yet, so the
//!   generated `repro.sh` documents that gap rather than silently inventing
//!   a working command.
//! - The verify op's own `manifest.json` `outcome` records post-truncation
//!   severity *counts* plus a `report.json`-bytes SHA-256, never per-
//!   diagnostic content (OBS-REQ-2) -- the diagnostics themselves live only
//!   in `report.json`, which is itself already content-free by
//!   `xenon_verify::report::Report`'s own design (`ObjectId`s, EMU
//!   geometry, closed class/severity enums, fixed message strings -- no
//!   deck text, same posture the render outcome's own `output_sha256`
//!   already established for image bytes).
//! - `error record` fields beyond a closed `kind` tag (see
//!   [`cli_render_error_kind`]) -- [`crate::render::CliRenderError`] is not
//!   yet mapped to SPEC-07's frozen numeric error catalog (a real public-
//!   API ticket [`crate::render`]'s own doc comments already flag), so this
//!   module does not fabricate a numeric `code` in `manifest.json` for it;
//!   the closed enum-shaped `kind` string is the OBS-REQ-2-safe interim.
//! - `xenon debug-bundle`/`xenon repro`'s `--bundle-include-input`/
//!   "explicit prompt" UX text (the v1.9 EXPANSION's own "Failure bundle"
//!   section) -- `xenon-cli`'s own `--include-input` flag is a plain flag,
//!   no interactive confirmation prompt (this workspace's CLI has no
//!   interactive-prompt machinery anywhere yet).
//! - The version-mismatch "printing the caveat" edge case (SPEC-19's own
//!   "Edge cases" section) is implemented as a hard refusal
//!   ([`ReproError::EngineVersionMismatch`]) unless the caller passes
//!   `force_version_mismatch: true`, at which point reproduction proceeds
//!   normally -- `xenon-cli`'s own `run_repro` prints the mismatch as part
//!   of the refusal message, satisfying "printing the caveat" without a
//!   separate structured caveat field.
//! - Anything about hosted-service bundles (OBS-REQ-9) or metrics
//!   (OBS-REQ-5) -- out of scope, same as round 1.

use std::io::Write;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use sha2::{Digest, Sha256};

use xenon_opc::container::{read_inventory, read_member_bytes, ContainerError, OpcLimits};
use xenon_opc::writer::{compress_member, write_zip, WriteError};
use xenon_verify::report::Report;

use crate::error::XnError;
use crate::obs::{write_json_string, JsonLineSubscriber, Level, TraceId};
use crate::render::{render_slide_by_index, render_slide_by_index_traced, CliRenderError};
use crate::trace::StageTrace;
use crate::verify::verify_document;

/// The v1.9 EXPANSION's own "Failure bundle" section names `bundle-0.1` as
/// the manifest schema version.
pub const BUNDLE_FORMAT_VERSION: &str = "bundle-0.1";

const MANIFEST_MEMBER: &str = "manifest.json";
const LOG_MEMBER: &str = "log.ndjson";
const REPORT_MEMBER: &str = "report.json";
/// SPEC-19's "Failure bundle (normative layout)" listing names this member
/// `stage_trace.json   # render trace if enabled`; see [`crate::trace`].
const STAGE_TRACE_MEMBER: &str = "stage_trace.json";
const REPRO_MEMBER: &str = "repro.sh";
const INPUT_MEMBER: &str = "input/deck.pptx";

const KIND_INVALID_SCALE: &str = "invalid_scale";
const KIND_INVALID_FORMAT: &str = "invalid_format";
const KIND_PACKAGE_OPEN_FAILED: &str = "package_open_failed";
const KIND_NO_SLIDE_PARTS: &str = "no_slide_parts";
const KIND_SLIDE_INDEX_OUT_OF_RANGE: &str = "slide_index_out_of_range";
const KIND_RENDER_FAILED: &str = "render_failed";

/// [`CliRenderError`]'s closed, content-free classification (OBS-REQ-2: an
/// error record may carry "codes", never the caller's raw scale/format
/// string or a document-derived detail) -- see this module's own top doc
/// comment for why this is a `&'static str` tag rather than a numeric
/// SPEC-07 error code.
fn cli_render_error_kind(e: &CliRenderError) -> &'static str {
    match e {
        CliRenderError::InvalidScale(_) => KIND_INVALID_SCALE,
        CliRenderError::InvalidFormat(_) => KIND_INVALID_FORMAT,
        CliRenderError::Package(_) => KIND_PACKAGE_OPEN_FAILED,
        CliRenderError::NoSlideParts => KIND_NO_SLIDE_PARTS,
        CliRenderError::SlideIndexOutOfRange { .. } => KIND_SLIDE_INDEX_OUT_OF_RANGE,
        CliRenderError::Render(_) => KIND_RENDER_FAILED,
    }
}

/// A dense `code` field for the bundle's own `log.ndjson` line (the
/// [`FIELD_KEY_ALLOWLIST`](crate::obs::FIELD_KEY_ALLOWLIST) `code` slot is
/// `u64`-typed, so the closed `kind` string above is re-mapped to a small
/// index here rather than logged as text -- OBS-REQ-2's field-type
/// discipline, not just its field-*key* discipline).
fn bundle_error_kind_code(kind: &str) -> u64 {
    match kind {
        KIND_INVALID_SCALE => 1,
        KIND_INVALID_FORMAT => 2,
        KIND_PACKAGE_OPEN_FAILED => 3,
        KIND_NO_SLIDE_PARTS => 4,
        KIND_SLIDE_INDEX_OUT_OF_RANGE => 5,
        KIND_RENDER_FAILED => 6,
        _ => u64::MAX,
    }
}

fn sha256_hex_owned(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    let mut s = String::with_capacity(64);
    for b in digest.iter() {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

/// The `xenon render` argument subset a debug bundle records (SPEC-11's own
/// `--slide`/`--scale`/`--format`, exactly [`render_slide_by_index`]'s own
/// parameter set) -- deliberately never a raw filesystem path (OBS-REQ-2).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RenderBundleOptions {
    pub slide: Option<u32>,
    pub scale: Option<String>,
    pub format: Option<String>,
}

/// One operation's recorded (or freshly reproduced) result, content-free:
/// a SHA-256 fingerprint + byte length on success, or a closed `kind` tag
/// on failure -- never the rendered bytes themselves, never the raw error
/// message text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BundleOutcome {
    Ok {
        output_sha256: String,
        output_len: u64,
    },
    Err {
        kind: String,
    },
}

impl BundleOutcome {
    fn from_render_result(result: &Result<Vec<u8>, CliRenderError>) -> Self {
        match result {
            Ok(bytes) => BundleOutcome::Ok {
                output_sha256: sha256_hex_owned(bytes),
                output_len: bytes.len() as u64,
            },
            Err(e) => BundleOutcome::Err {
                kind: cli_render_error_kind(e).to_string(),
            },
        }
    }
}

/// A parsed `manifest.json` (see this module's own top doc comment for the
/// exact schema this slice writes and reads back).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BundleManifest {
    pub bundle_version: String,
    pub engine_version: String,
    pub platform: String,
    pub trace: String,
    pub op: String,
    pub options: RenderBundleOptions,
    pub input_sha256: String,
    pub input_included: bool,
    pub outcome: BundleOutcome,
}

// ---- minimal, schema-specific JSON (write side reuses `crate::obs`'s
// escaper; read side is a small hand-rolled parser -- see this module's
// own top doc comment on why no JSON crate: a new dependency needs its own
// intake note first, and this manifest's own shape (flat + two one-level-
// nested objects, no arrays) does not need a general-purpose parser). ----

#[derive(Debug, Clone, PartialEq)]
enum JsonValue {
    Null,
    Bool(bool),
    Num(u64),
    Str(String),
    Object(Vec<(String, JsonValue)>),
}

impl JsonValue {
    /// Last-write-wins lookup (`.rev()` before the first match): a
    /// duplicate key in the object is a real, if pathological, JSON
    /// document, and this project's own standing test discipline treats
    /// "does overwriting an already-populated value work" as a distinct
    /// case from "does filling an absent one work" -- see
    /// `json_object_get_returns_last_value_for_a_duplicate_key` below.
    fn get(&self, key: &str) -> Option<&JsonValue> {
        match self {
            JsonValue::Object(pairs) => pairs.iter().rev().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    fn as_str(&self) -> Option<&str> {
        match self {
            JsonValue::Str(s) => Some(s),
            _ => None,
        }
    }

    fn as_u64(&self) -> Option<u64> {
        match self {
            JsonValue::Num(n) => Some(*n),
            _ => None,
        }
    }

    fn as_bool(&self) -> Option<bool> {
        match self {
            JsonValue::Bool(b) => Some(*b),
            _ => None,
        }
    }
}

struct JsonParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> JsonParser<'a> {
    fn new(s: &'a str) -> Self {
        JsonParser {
            bytes: s.as_bytes(),
            pos: 0,
        }
    }

    fn skip_ws(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.pos += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn expect_lit(&mut self, lit: &str) -> Option<()> {
        if self.bytes[self.pos..].starts_with(lit.as_bytes()) {
            self.pos += lit.len();
            Some(())
        } else {
            None
        }
    }

    fn parse_value(&mut self) -> Option<JsonValue> {
        self.skip_ws();
        match self.peek()? {
            b'{' => self.parse_object(),
            b'"' => self.parse_string().map(JsonValue::Str),
            b't' => {
                self.expect_lit("true")?;
                Some(JsonValue::Bool(true))
            }
            b'f' => {
                self.expect_lit("false")?;
                Some(JsonValue::Bool(false))
            }
            b'n' => {
                self.expect_lit("null")?;
                Some(JsonValue::Null)
            }
            b'0'..=b'9' => self.parse_number(),
            _ => None,
        }
    }

    fn parse_number(&mut self) -> Option<JsonValue> {
        let start = self.pos;
        while matches!(self.peek(), Some(b'0'..=b'9')) {
            self.pos += 1;
        }
        if self.pos == start {
            return None;
        }
        let s = core::str::from_utf8(&self.bytes[start..self.pos]).ok()?;
        s.parse::<u64>().ok().map(JsonValue::Num)
    }

    fn parse_string(&mut self) -> Option<String> {
        if self.peek() != Some(b'"') {
            return None;
        }
        self.pos += 1;
        let mut out: Vec<u8> = Vec::new();
        loop {
            let b = *self.bytes.get(self.pos)?;
            self.pos += 1;
            match b {
                b'"' => return String::from_utf8(out).ok(),
                b'\\' => {
                    let esc = *self.bytes.get(self.pos)?;
                    self.pos += 1;
                    match esc {
                        b'"' => out.push(b'"'),
                        b'\\' => out.push(b'\\'),
                        b'/' => out.push(b'/'),
                        b'n' => out.push(b'\n'),
                        b't' => out.push(b'\t'),
                        b'r' => out.push(b'\r'),
                        b'u' => {
                            let hex = core::str::from_utf8(self.bytes.get(self.pos..self.pos + 4)?)
                                .ok()?;
                            let cp = u32::from_str_radix(hex, 16).ok()?;
                            self.pos += 4;
                            let ch = char::from_u32(cp)?;
                            let mut buf = [0u8; 4];
                            out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
                        }
                        _ => return None,
                    }
                }
                other => out.push(other),
            }
        }
    }

    fn parse_object(&mut self) -> Option<JsonValue> {
        if self.peek() != Some(b'{') {
            return None;
        }
        self.pos += 1;
        let mut pairs = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Some(JsonValue::Object(pairs));
        }
        loop {
            self.skip_ws();
            let key = self.parse_string()?;
            self.skip_ws();
            if self.peek() != Some(b':') {
                return None;
            }
            self.pos += 1;
            let value = self.parse_value()?;
            pairs.push((key, value));
            self.skip_ws();
            match self.peek()? {
                b',' => self.pos += 1,
                b'}' => {
                    self.pos += 1;
                    return Some(JsonValue::Object(pairs));
                }
                _ => return None,
            }
        }
    }
}

fn parse_json(s: &str) -> Option<JsonValue> {
    let mut p = JsonParser::new(s);
    let v = p.parse_value()?;
    p.skip_ws();
    if p.pos == p.bytes.len() {
        Some(v)
    } else {
        None
    }
}

fn write_options_json(out: &mut String, options: &RenderBundleOptions) {
    out.push('{');
    out.push_str("\"slide\":");
    match options.slide {
        Some(n) => out.push_str(&n.to_string()),
        None => out.push_str("null"),
    }
    out.push_str(",\"scale\":");
    match &options.scale {
        Some(s) => write_json_string(out, s),
        None => out.push_str("null"),
    }
    out.push_str(",\"format\":");
    match &options.format {
        Some(s) => write_json_string(out, s),
        None => out.push_str("null"),
    }
    out.push('}');
}

fn write_outcome_json(out: &mut String, outcome: &BundleOutcome) {
    out.push('{');
    match outcome {
        BundleOutcome::Ok {
            output_sha256,
            output_len,
        } => {
            out.push_str("\"status\":\"ok\",\"output_sha256\":");
            write_json_string(out, output_sha256);
            out.push_str(",\"output_len\":");
            out.push_str(&output_len.to_string());
        }
        BundleOutcome::Err { kind } => {
            out.push_str("\"status\":\"error\",\"kind\":");
            write_json_string(out, kind);
        }
    }
    out.push('}');
}

/// Writes `manifest.json`'s exact key order (this function's own doc
/// comment on [`BundleManifest`] states the schema; the order here --
/// bundle_version, engine_version, platform, trace, op, options,
/// input_sha256, input_included, outcome -- is itself part of what
/// `render_manifest_json_key_order_is_exact` pins, same "order is a fact
/// under test" posture `crate::obs::render_json_line`'s own tests hold).
fn render_manifest_json(
    trace: &str,
    engine_version: &str,
    platform: &str,
    options: &RenderBundleOptions,
    input_sha256: &str,
    input_included: bool,
    outcome: &BundleOutcome,
) -> String {
    let mut out = String::with_capacity(320);
    out.push('{');
    out.push_str("\"bundle_version\":");
    write_json_string(&mut out, BUNDLE_FORMAT_VERSION);
    out.push_str(",\"engine_version\":");
    write_json_string(&mut out, engine_version);
    out.push_str(",\"platform\":");
    write_json_string(&mut out, platform);
    out.push_str(",\"trace\":");
    write_json_string(&mut out, trace);
    out.push_str(",\"op\":");
    write_json_string(&mut out, "render");
    out.push_str(",\"options\":");
    write_options_json(&mut out, options);
    out.push_str(",\"input_sha256\":");
    write_json_string(&mut out, input_sha256);
    out.push_str(",\"input_included\":");
    out.push_str(if input_included { "true" } else { "false" });
    out.push_str(",\"outcome\":");
    write_outcome_json(&mut out, outcome);
    out.push('}');
    out
}

fn parse_manifest_json(text: &str) -> Option<BundleManifest> {
    let root = parse_json(text)?;
    let bundle_version = root.get("bundle_version")?.as_str()?.to_string();
    let engine_version = root.get("engine_version")?.as_str()?.to_string();
    let platform = root.get("platform")?.as_str()?.to_string();
    let trace = root.get("trace")?.as_str()?.to_string();
    let op = root.get("op")?.as_str()?.to_string();

    let options_v = root.get("options")?;
    let slide = match options_v.get("slide")? {
        JsonValue::Null => None,
        v => Some(u32::try_from(v.as_u64()?).ok()?),
    };
    let scale = match options_v.get("scale")? {
        JsonValue::Null => None,
        v => Some(v.as_str()?.to_string()),
    };
    let format = match options_v.get("format")? {
        JsonValue::Null => None,
        v => Some(v.as_str()?.to_string()),
    };

    let input_sha256 = root.get("input_sha256")?.as_str()?.to_string();
    let input_included = root.get("input_included")?.as_bool()?;

    let outcome_v = root.get("outcome")?;
    let outcome = match outcome_v.get("status")?.as_str()? {
        "ok" => BundleOutcome::Ok {
            output_sha256: outcome_v.get("output_sha256")?.as_str()?.to_string(),
            output_len: outcome_v.get("output_len")?.as_u64()?,
        },
        "error" => BundleOutcome::Err {
            kind: outcome_v.get("kind")?.as_str()?.to_string(),
        },
        _ => return None,
    };

    Some(BundleManifest {
        bundle_version,
        engine_version,
        platform,
        trace,
        op,
        options: RenderBundleOptions {
            slide,
            scale,
            format,
        },
        input_sha256,
        input_included,
        outcome,
    })
}

/// `repro.sh` (v1.9 EXPANSION "Failure bundle": "exact CLI invocation to
/// replay (paths templated)") -- `$INPUT`/`$OUT` are always the literal
/// two-character-prefixed shell variable names, never a real filesystem
/// path (OBS-REQ-2).
fn render_repro_sh(engine_version: &str, options: &RenderBundleOptions) -> String {
    let mut cmd = String::from("xenon render $INPUT");
    if let Some(n) = options.slide {
        cmd.push_str(&format!(" --slide {n}"));
    }
    if let Some(s) = &options.scale {
        cmd.push_str(&format!(" --scale {s}"));
    }
    if let Some(f) = &options.format {
        cmd.push_str(&format!(" --format {f}"));
    }
    cmd.push_str(" -o $OUT");
    format!(
        "#!/bin/sh\n\
         # SPEC-19 OBS-REQ-7/8 repro script (bundle-0.1). $INPUT/$OUT are\n\
         # templates -- substitute the deck path (input/deck.pptx if this\n\
         # bundle was built with --include-input) and the desired output\n\
         # path before running.\n\
         #\n\
         # engine version this bundle was captured on: {engine_version}\n\
         set -e\n\
         {cmd}\n"
    )
}

/// A `Write` sink backed by a shared, growable byte buffer -- this
/// module's own private capture point for `log.ndjson` (independent of
/// whatever the ambient `XENON_LOG`-installed subscriber, if any, is doing
/// on the calling thread: [`crate::obs::with_scoped_subscriber`] nests
/// subscribers, so this scoped one shadows it for exactly the duration of
/// the captured render call and nothing else).
#[derive(Clone, Default)]
struct BundleLogSink(Arc<Mutex<Vec<u8>>>);

impl Write for BundleLogSink {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        // Same "engine latency never depends on sinks" posture
        // `JsonLineSubscriber::event` itself already takes (SPEC-19 Edge
        // cases: "trace flag on a poisoned handle -- static info only"):
        // a poisoned mutex drops the write rather than propagating a panic.
        if let Ok(mut buf_guard) = self.0.lock() {
            buf_guard.extend_from_slice(buf);
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Assemble a debug bundle (ZIP bytes) for one `xenon render`-shaped
/// invocation: runs the render, captures its own structured log line, and
/// writes `manifest.json`/`log.ndjson`/`repro.sh` (+ `input/deck.pptx` iff
/// `include_input`) in that fixed order (see this module's own top doc
/// comment). Building a bundle **succeeds** whether the captured render
/// itself succeeded or failed -- a bundle documenting a failure is the
/// whole point of DET-REQ-4's "failure bundles are this format" citation;
/// only a ZIP-assembly-level problem (see [`WriteError`]) is a genuine
/// `Err` here.
pub fn build_render_debug_bundle(
    deck_bytes: &[u8],
    options: &RenderBundleOptions,
    engine_version: &'static str,
    include_input: bool,
) -> Result<Vec<u8>, WriteError> {
    let trace = TraceId::new_random();
    let input_sha256 = sha256_hex_owned(deck_bytes);
    let platform = format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH);

    let log_buf: Arc<Mutex<Vec<u8>>> = Arc::new(Mutex::new(Vec::new()));
    let sink = BundleLogSink(log_buf.clone());
    let subscriber = JsonLineSubscriber::new(sink, engine_version, Level::TRACE);

    // The `log_event!` call must happen *inside* the scoped-subscriber
    // closure: `with_scoped_subscriber` only installs `subscriber` as the
    // thread-local default for the duration of the closure it wraps --
    // logging after it returns (even using the same `trace`/timing values)
    // would emit into whatever was installed before (typically nothing),
    // never into `log_buf`, silently producing an empty `log.ndjson`.
    // SPEC-19 OBS-REQ-6: a debug bundle is by construction the "enabled"
    // case of the normative layout's own `stage_trace.json # render trace
    // if enabled`, so the captured render runs with tracing on. Every
    // other caller of the render path keeps a `StageTrace::disabled()`,
    // which reads no clock at all.
    let mut stage_trace = StageTrace::enabled();
    let started = Instant::now();
    let outcome = crate::obs::with_scoped_subscriber(subscriber, || {
        let result = render_slide_by_index_traced(
            deck_bytes,
            options.slide,
            options.scale.as_deref(),
            options.format.as_deref(),
            &mut stage_trace,
        );
        let dur_us = u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX);
        let outcome = BundleOutcome::from_render_result(&result);
        let code = match &outcome {
            BundleOutcome::Ok { .. } => 0,
            BundleOutcome::Err { kind } => bundle_error_kind_code(kind),
        };
        crate::log_event!(
            Level::INFO,
            &trace,
            "render",
            "api.dispatch",
            dur_us = dur_us,
            code = code,
        );
        outcome
    });

    let manifest_json = render_manifest_json(
        trace.as_str(),
        engine_version,
        &platform,
        options,
        &input_sha256,
        include_input,
        &outcome,
    );
    let repro_sh = render_repro_sh(engine_version, options);
    let stage_trace_json = stage_trace.to_json_string(trace.as_str(), "render", engine_version);

    // Member order follows SPEC-19's own layout listing (manifest, log,
    // report [render has none], stage_trace, repro, input).
    let mut members = vec![
        compress_member(
            MANIFEST_MEMBER.as_bytes().to_vec(),
            manifest_json.as_bytes(),
        ),
        compress_member(
            LOG_MEMBER.as_bytes().to_vec(),
            &log_buf.lock().unwrap_or_else(|e| e.into_inner()),
        ),
        compress_member(
            STAGE_TRACE_MEMBER.as_bytes().to_vec(),
            stage_trace_json.as_bytes(),
        ),
        compress_member(REPRO_MEMBER.as_bytes().to_vec(), repro_sh.as_bytes()),
    ];
    if include_input {
        members.push(compress_member(
            INPUT_MEMBER.as_bytes().to_vec(),
            deck_bytes,
        ));
    }

    write_zip(&members)
}

/// [`reproduce_render_debug_bundle`]'s own outcome: whether the freshly
/// re-run operation matched the bundle's recorded [`BundleOutcome`]
/// exactly (OBS-REQ-8's "byte-identical" acceptance, restated for this
/// slice's own content-free fingerprint form) or diverged from it (both
/// outcomes attached, DET-REQ-4's "divergence section" in miniature).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReproOutcome {
    Identical,
    Diverged {
        recorded: BundleOutcome,
        actual: BundleOutcome,
    },
}

/// Everything that can stop reproduction *before* a fresh outcome even
/// exists to compare -- as opposed to [`ReproOutcome::Diverged`], which is
/// a completed, meaningful comparison whose answer happens to be "no
/// match".
#[derive(Debug)]
pub enum ReproError {
    NotAZip(ContainerError),
    MissingMember(&'static str),
    ManifestUnparsable,
    UnsupportedBundleVersion(String),
    /// SPEC-19 Edge cases: "bundle of a deck that no longer reproduces
    /// after engine upgrade... repro tool refuses version mismatch unless
    /// `--force`". Never hit when `force` is passed.
    EngineVersionMismatch {
        bundle: String,
        running: String,
    },
    /// Neither `input/deck.pptx` is present in the bundle, nor did the
    /// caller supply deck bytes of their own.
    MissingInput,
    /// The caller supplied deck bytes, but their SHA-256 does not match
    /// the bundle's own recorded `input_sha256` -- not the deck this
    /// bundle was built from.
    InputMismatch,
    /// [`reproduce_debug_bundle`]'s own dispatch failure: the bundle's
    /// recorded `manifest.json` `"op"` field names something other than
    /// the two ops this crate can build (`"render"`/`"verify"`) --
    /// deliberately refused rather than guessing which reproducer to run.
    UnsupportedOp(String),
}

impl core::fmt::Display for ReproError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            ReproError::NotAZip(e) => write!(f, "bundle is not a valid ZIP container: {e}"),
            ReproError::MissingMember(name) => {
                write!(f, "bundle is missing required member {name:?}")
            }
            ReproError::ManifestUnparsable => write!(f, "bundle's manifest.json is unparsable"),
            ReproError::UnsupportedBundleVersion(v) => {
                write!(
                    f,
                    "unsupported bundle format version {v:?} (expected {BUNDLE_FORMAT_VERSION:?})"
                )
            }
            ReproError::EngineVersionMismatch { bundle, running } => write!(
                f,
                "bundle was captured on engine {bundle:?}, this is engine {running:?} -- \
                 refusing to reproduce across an engine-version change without --force \
                 (the reproduced behavior is not guaranteed to match after an upgrade)"
            ),
            ReproError::MissingInput => write!(
                f,
                "bundle does not include the input deck; re-supply it with --input"
            ),
            ReproError::InputMismatch => write!(
                f,
                "supplied input deck's SHA-256 does not match the bundle's recorded input_sha256"
            ),
            ReproError::UnsupportedOp(op) => write!(
                f,
                "bundle's manifest.json names an unsupported op {op:?} (expected \"render\" or \"verify\")"
            ),
        }
    }
}

impl std::error::Error for ReproError {}

/// OBS-REQ-8: given `bundle_zip` bytes and, if the bundle itself does not
/// include `input/deck.pptx`, the caller's own re-supplied `deck_bytes`
/// (checked against the bundle's recorded `input_sha256` -- never trusted
/// blindly), re-run the exact recorded `xenon render` invocation and
/// report whether the outcome is identical to what the bundle recorded.
///
/// `running_engine_version` is compared against the bundle's own recorded
/// `engine_version`; a mismatch refuses (`Err(EngineVersionMismatch)`)
/// unless `force` is `true` (SPEC-19 Edge cases).
pub fn reproduce_render_debug_bundle(
    bundle_zip: &[u8],
    supplied_deck_bytes: Option<&[u8]>,
    running_engine_version: &str,
    force: bool,
) -> Result<(BundleManifest, ReproOutcome), ReproError> {
    let limits = OpcLimits::default();
    let inventory = read_inventory(bundle_zip, &limits).map_err(ReproError::NotAZip)?;

    let manifest_entry = inventory
        .members
        .iter()
        .find(|m| m.name_raw.as_slice() == MANIFEST_MEMBER.as_bytes())
        .ok_or(ReproError::MissingMember(MANIFEST_MEMBER))?;
    let manifest_bytes = read_member_bytes(bundle_zip, manifest_entry, &limits)
        .map_err(ReproError::NotAZip)?
        .bytes;
    let manifest_text =
        String::from_utf8(manifest_bytes).map_err(|_| ReproError::ManifestUnparsable)?;
    let manifest = parse_manifest_json(&manifest_text).ok_or(ReproError::ManifestUnparsable)?;

    if manifest.bundle_version != BUNDLE_FORMAT_VERSION {
        return Err(ReproError::UnsupportedBundleVersion(
            manifest.bundle_version.clone(),
        ));
    }
    if manifest.engine_version != running_engine_version && !force {
        return Err(ReproError::EngineVersionMismatch {
            bundle: manifest.engine_version.clone(),
            running: running_engine_version.to_string(),
        });
    }

    let deck_bytes: Vec<u8> = match inventory
        .members
        .iter()
        .find(|m| m.name_raw.as_slice() == INPUT_MEMBER.as_bytes())
    {
        Some(input_entry) => {
            read_member_bytes(bundle_zip, input_entry, &limits)
                .map_err(ReproError::NotAZip)?
                .bytes
        }
        None => {
            let supplied = supplied_deck_bytes.ok_or(ReproError::MissingInput)?;
            if sha256_hex_owned(supplied) != manifest.input_sha256 {
                return Err(ReproError::InputMismatch);
            }
            supplied.to_vec()
        }
    };

    let result = render_slide_by_index(
        &deck_bytes,
        manifest.options.slide,
        manifest.options.scale.as_deref(),
        manifest.options.format.as_deref(),
    );
    let actual = BundleOutcome::from_render_result(&result);

    let outcome = if actual == manifest.outcome {
        ReproOutcome::Identical
    } else {
        ReproOutcome::Diverged {
            recorded: manifest.outcome.clone(),
            actual,
        }
    };
    Ok((manifest, outcome))
}

// ==================== verify op (round 3) ====================
//
// A parallel, additive set of types/functions for the `verify` bundle
// shape -- kept separate from the `render` op's own `BundleManifest`/
// `RenderBundleOptions`/`BundleOutcome` (rather than generalizing those
// types to cover both ops) so this round's addition cannot regress any of
// round 2's already-passing render-bundle behavior or tests: every
// existing `render`-op function above is byte-for-byte unchanged.

/// The verify op's own outcome, content-free per OBS-REQ-2 (same posture
/// [`BundleOutcome`] already holds for the render op): success records a
/// SHA-256 fingerprint of the exact `report.json` bytes this bundle also
/// carries as a real member (the OBS-REQ-8 "byte-identical report"
/// comparator, made concrete) plus [`xenon_verify::report::Summary`]'s own
/// post-truncation severity counts -- never a diagnostic's message text or
/// geometry, which live only in `report.json` itself. Failure records
/// [`XnError::name`]'s already-frozen SPEC-07 catalog symbol (`verify_document`'s
/// own `Result::Err` type), reusing the real catalog rather than a second,
/// bundle-private tag the way [`cli_render_error_kind`] has to (that
/// function's own doc comment states why: `CliRenderError` has no catalog
/// mapping yet. `XnError` already does.).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VerifyOutcome {
    Ok {
        report_sha256: String,
        errors: u32,
        warnings: u32,
        infos: u32,
    },
    Err {
        kind: String,
    },
}

impl VerifyOutcome {
    /// `report_json` is `Some` exactly when `result` is `Ok` (the caller
    /// always has one in that case, having just built it to write the
    /// `report.json` member) -- `None` otherwise.
    fn from_verify_result(result: &Result<Report, XnError>, report_json: Option<&str>) -> Self {
        match result {
            Ok(report) => VerifyOutcome::Ok {
                report_sha256: sha256_hex_owned(report_json.unwrap_or_default().as_bytes()),
                errors: report.summary.errors,
                warnings: report.summary.warnings,
                infos: report.summary.infos,
            },
            Err(e) => VerifyOutcome::Err {
                kind: e.name().to_string(),
            },
        }
    }
}

/// A parsed verify-op `manifest.json` (see [`build_verify_debug_bundle`]'s
/// own doc comment for the exact schema written).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifyBundleManifest {
    pub bundle_version: String,
    pub engine_version: String,
    pub platform: String,
    pub trace: String,
    pub op: String,
    pub input_sha256: String,
    pub input_included: bool,
    pub outcome: VerifyOutcome,
}

fn write_verify_outcome_json(out: &mut String, outcome: &VerifyOutcome) {
    out.push('{');
    match outcome {
        VerifyOutcome::Ok {
            report_sha256,
            errors,
            warnings,
            infos,
        } => {
            out.push_str("\"status\":\"ok\",\"report_sha256\":");
            write_json_string(out, report_sha256);
            out.push_str(",\"errors\":");
            out.push_str(&errors.to_string());
            out.push_str(",\"warnings\":");
            out.push_str(&warnings.to_string());
            out.push_str(",\"infos\":");
            out.push_str(&infos.to_string());
        }
        VerifyOutcome::Err { kind } => {
            out.push_str("\"status\":\"error\",\"kind\":");
            write_json_string(out, kind);
        }
    }
    out.push('}');
}

/// Writes the verify-op `manifest.json`'s exact key order -- deliberately
/// the same top-level key sequence as the render op's own
/// [`render_manifest_json`] (`bundle_version, engine_version, platform,
/// trace, op, options, input_sha256, input_included, outcome`), with
/// `options` always the empty object: `verify_document` takes no caller
/// options today (no `--tolerances`/`--limits-profile` surface exists in
/// this workspace yet), so there is honestly nothing to record there, not
/// an omitted field.
fn render_verify_manifest_json(
    trace: &str,
    engine_version: &str,
    platform: &str,
    input_sha256: &str,
    input_included: bool,
    outcome: &VerifyOutcome,
) -> String {
    let mut out = String::with_capacity(256);
    out.push('{');
    out.push_str("\"bundle_version\":");
    write_json_string(&mut out, BUNDLE_FORMAT_VERSION);
    out.push_str(",\"engine_version\":");
    write_json_string(&mut out, engine_version);
    out.push_str(",\"platform\":");
    write_json_string(&mut out, platform);
    out.push_str(",\"trace\":");
    write_json_string(&mut out, trace);
    out.push_str(",\"op\":");
    write_json_string(&mut out, "verify");
    out.push_str(",\"options\":{}");
    out.push_str(",\"input_sha256\":");
    write_json_string(&mut out, input_sha256);
    out.push_str(",\"input_included\":");
    out.push_str(if input_included { "true" } else { "false" });
    out.push_str(",\"outcome\":");
    write_verify_outcome_json(&mut out, outcome);
    out.push('}');
    out
}

fn parse_verify_manifest_json(text: &str) -> Option<VerifyBundleManifest> {
    let root = parse_json(text)?;
    let bundle_version = root.get("bundle_version")?.as_str()?.to_string();
    let engine_version = root.get("engine_version")?.as_str()?.to_string();
    let platform = root.get("platform")?.as_str()?.to_string();
    let trace = root.get("trace")?.as_str()?.to_string();
    let op = root.get("op")?.as_str()?.to_string();

    let input_sha256 = root.get("input_sha256")?.as_str()?.to_string();
    let input_included = root.get("input_included")?.as_bool()?;

    let outcome_v = root.get("outcome")?;
    let outcome = match outcome_v.get("status")?.as_str()? {
        "ok" => VerifyOutcome::Ok {
            report_sha256: outcome_v.get("report_sha256")?.as_str()?.to_string(),
            errors: u32::try_from(outcome_v.get("errors")?.as_u64()?).ok()?,
            warnings: u32::try_from(outcome_v.get("warnings")?.as_u64()?).ok()?,
            infos: u32::try_from(outcome_v.get("infos")?.as_u64()?).ok()?,
        },
        "error" => VerifyOutcome::Err {
            kind: outcome_v.get("kind")?.as_str()?.to_string(),
        },
        _ => return None,
    };

    Some(VerifyBundleManifest {
        bundle_version,
        engine_version,
        platform,
        trace,
        op,
        input_sha256,
        input_included,
        outcome,
    })
}

/// `repro.sh` for a verify-op bundle. **Honesty note**: spec19.tex's own
/// "Failure bundle (normative layout)" section gives a worked example
/// (`xenon verify --json --tolerances 1 --limits-profile default $INPUT >
/// report.json`) that this module reuses verbatim -- but no standalone
/// `xenon verify` CLI subcommand exists in this workspace yet (only `xenon
/// debug-bundle FILE --op verify` does, calling `verify_document`
/// directly). Printing the spec's own literal text documents the intended
/// future shape rather than silently inventing a different, currently-
/// runnable command this bundle format did not actually capture.
fn verify_repro_sh(engine_version: &str) -> String {
    format!(
        "#!/bin/sh\n\
         # SPEC-19 OBS-REQ-7/8 repro script (bundle-0.1), verify op. $INPUT is a\n\
         # template -- substitute the deck path (input/deck.pptx if this\n\
         # bundle was built with --include-input) before running.\n\
         #\n\
         # NOTE: no standalone \"xenon verify\" CLI subcommand exists in this\n\
         # workspace yet -- this is spec19.tex's own worked repro.sh example\n\
         # verbatim (the documented target shape), not a command this\n\
         # workspace can actually run today. Use\n\
         # \"xenon debug-bundle $INPUT --op verify -o bundle.zip\" and unzip\n\
         # report.json out of it for the real equivalent this engine ships.\n\
         #\n\
         # engine version this bundle was captured on: {engine_version}\n\
         set -e\n\
         xenon verify --json --tolerances 1 --limits-profile default $INPUT > report.json\n"
    )
}

/// Assemble a verify-op debug bundle (ZIP bytes): runs
/// [`crate::verify::verify_document`], captures its own structured log
/// line, and writes `manifest.json`/`log.ndjson`/`report.json` (iff
/// `verify_document` returned `Ok`)/`repro.sh` (+ `input/deck.pptx` iff
/// `include_input`) in that fixed order -- the same "Failure bundle
/// (normative layout)" member sequence spec19.tex itself lists
/// (`manifest.json, log.ndjson, report.json, stage_trace.json, repro.sh,
/// input/`), minus `stage_trace.json` (still out of scope, see this
/// module's own top doc comment). Building a bundle **succeeds** whether
/// the captured verify itself succeeded or failed -- same DET-REQ-4
/// posture [`build_render_debug_bundle`] already holds; a failed verify
/// just means `report.json` is legitimately absent from this particular
/// bundle.
pub fn build_verify_debug_bundle(
    deck_bytes: &[u8],
    engine_version: &'static str,
    include_input: bool,
) -> Result<Vec<u8>, WriteError> {
    let trace = TraceId::new_random();
    let input_sha256 = sha256_hex_owned(deck_bytes);
    let platform = format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH);

    let log_buf: Arc<Mutex<Vec<u8>>> = Arc::new(Mutex::new(Vec::new()));
    let sink = BundleLogSink(log_buf.clone());
    let subscriber = JsonLineSubscriber::new(sink, engine_version, Level::TRACE);

    let started = Instant::now();
    // See `build_render_debug_bundle`'s own doc comment on why `log_event!`
    // must run inside the scoped-subscriber closure.
    let (outcome, report_json): (VerifyOutcome, Option<String>) =
        crate::obs::with_scoped_subscriber(subscriber, || {
            let result = verify_document(deck_bytes);
            let dur_us = u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX);
            let report_json = result.as_ref().ok().map(Report::to_json_string);
            let outcome = VerifyOutcome::from_verify_result(&result, report_json.as_deref());
            let code: u64 = match &result {
                Ok(_) => 0,
                // Reuses the real frozen SPEC-07 catalog code directly
                // (`XnError::code()`), unlike the render op's own
                // `bundle_error_kind_code`, which has to invent a local
                // mapping because `CliRenderError` has no catalog mapping
                // yet -- `XnError` already does.
                Err(e) => u64::try_from(e.code()).unwrap_or(u64::MAX),
            };
            crate::log_event!(
                Level::INFO,
                &trace,
                "verify",
                "api.dispatch",
                dur_us = dur_us,
                code = code,
            );
            (outcome, report_json)
        });

    let manifest_json = render_verify_manifest_json(
        trace.as_str(),
        engine_version,
        &platform,
        &input_sha256,
        include_input,
        &outcome,
    );
    let repro_sh = verify_repro_sh(engine_version);

    let mut members = vec![
        compress_member(
            MANIFEST_MEMBER.as_bytes().to_vec(),
            manifest_json.as_bytes(),
        ),
        compress_member(
            LOG_MEMBER.as_bytes().to_vec(),
            &log_buf.lock().unwrap_or_else(|e| e.into_inner()),
        ),
    ];
    if let Some(report_json) = &report_json {
        members.push(compress_member(
            REPORT_MEMBER.as_bytes().to_vec(),
            report_json.as_bytes(),
        ));
    }
    members.push(compress_member(
        REPRO_MEMBER.as_bytes().to_vec(),
        repro_sh.as_bytes(),
    ));
    if include_input {
        members.push(compress_member(
            INPUT_MEMBER.as_bytes().to_vec(),
            deck_bytes,
        ));
    }

    write_zip(&members)
}

/// [`reproduce_verify_debug_bundle`]'s own outcome -- the verify-op mirror
/// of [`ReproOutcome`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VerifyReproOutcome {
    Identical,
    Diverged {
        recorded: VerifyOutcome,
        actual: VerifyOutcome,
    },
}

/// OBS-REQ-8 for the verify op: given `bundle_zip` bytes and, if the
/// bundle itself does not include `input/deck.pptx`, the caller's own
/// re-supplied `deck_bytes` (checked against the bundle's recorded
/// `input_sha256`, never trusted blindly), re-run `verify_document` and
/// report whether the outcome (in particular the `report.json`-bytes
/// SHA-256, this op's own literal "byte-identical report" comparator) is
/// identical to what the bundle recorded.
pub fn reproduce_verify_debug_bundle(
    bundle_zip: &[u8],
    supplied_deck_bytes: Option<&[u8]>,
    running_engine_version: &str,
    force: bool,
) -> Result<(VerifyBundleManifest, VerifyReproOutcome), ReproError> {
    let limits = OpcLimits::default();
    let inventory = read_inventory(bundle_zip, &limits).map_err(ReproError::NotAZip)?;

    let manifest_entry = inventory
        .members
        .iter()
        .find(|m| m.name_raw.as_slice() == MANIFEST_MEMBER.as_bytes())
        .ok_or(ReproError::MissingMember(MANIFEST_MEMBER))?;
    let manifest_bytes = read_member_bytes(bundle_zip, manifest_entry, &limits)
        .map_err(ReproError::NotAZip)?
        .bytes;
    let manifest_text =
        String::from_utf8(manifest_bytes).map_err(|_| ReproError::ManifestUnparsable)?;
    let manifest =
        parse_verify_manifest_json(&manifest_text).ok_or(ReproError::ManifestUnparsable)?;

    if manifest.bundle_version != BUNDLE_FORMAT_VERSION {
        return Err(ReproError::UnsupportedBundleVersion(
            manifest.bundle_version.clone(),
        ));
    }
    if manifest.engine_version != running_engine_version && !force {
        return Err(ReproError::EngineVersionMismatch {
            bundle: manifest.engine_version.clone(),
            running: running_engine_version.to_string(),
        });
    }

    let deck_bytes: Vec<u8> = match inventory
        .members
        .iter()
        .find(|m| m.name_raw.as_slice() == INPUT_MEMBER.as_bytes())
    {
        Some(input_entry) => {
            read_member_bytes(bundle_zip, input_entry, &limits)
                .map_err(ReproError::NotAZip)?
                .bytes
        }
        None => {
            let supplied = supplied_deck_bytes.ok_or(ReproError::MissingInput)?;
            if sha256_hex_owned(supplied) != manifest.input_sha256 {
                return Err(ReproError::InputMismatch);
            }
            supplied.to_vec()
        }
    };

    let result = verify_document(&deck_bytes);
    let report_json = result.as_ref().ok().map(Report::to_json_string);
    let actual = VerifyOutcome::from_verify_result(&result, report_json.as_deref());

    let outcome = if actual == manifest.outcome {
        VerifyReproOutcome::Identical
    } else {
        VerifyReproOutcome::Diverged {
            recorded: manifest.outcome.clone(),
            actual,
        }
    };
    Ok((manifest, outcome))
}

/// Peek a bundle's own recorded `manifest.json` `"op"` field without
/// committing to either op-specific parser -- [`reproduce_debug_bundle`]'s
/// own dispatch key.
fn peek_bundle_op(bundle_zip: &[u8]) -> Result<String, ReproError> {
    let limits = OpcLimits::default();
    let inventory = read_inventory(bundle_zip, &limits).map_err(ReproError::NotAZip)?;
    let manifest_entry = inventory
        .members
        .iter()
        .find(|m| m.name_raw.as_slice() == MANIFEST_MEMBER.as_bytes())
        .ok_or(ReproError::MissingMember(MANIFEST_MEMBER))?;
    let manifest_bytes = read_member_bytes(bundle_zip, manifest_entry, &limits)
        .map_err(ReproError::NotAZip)?
        .bytes;
    let manifest_text =
        String::from_utf8(manifest_bytes).map_err(|_| ReproError::ManifestUnparsable)?;
    let root = parse_json(&manifest_text).ok_or(ReproError::ManifestUnparsable)?;
    root.get("op")
        .and_then(JsonValue::as_str)
        .map(str::to_string)
        .ok_or(ReproError::ManifestUnparsable)
}

/// A reproduced bundle's result, tagged by which op it actually was --
/// [`reproduce_debug_bundle`]'s own return type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReproResult {
    Render(BundleManifest, ReproOutcome),
    Verify(VerifyBundleManifest, VerifyReproOutcome),
}

/// The op-dispatching OBS-REQ-8 entry point: reads `bundle_zip`'s own
/// recorded `manifest.json` `"op"` field and routes to whichever of
/// [`reproduce_render_debug_bundle`]/[`reproduce_verify_debug_bundle`]
/// actually applies. This is the one function `xenon-cli`'s `repro`
/// subcommand calls -- callers never need to know in advance which op
/// built a given bundle.
pub fn reproduce_debug_bundle(
    bundle_zip: &[u8],
    supplied_deck_bytes: Option<&[u8]>,
    running_engine_version: &str,
    force: bool,
) -> Result<ReproResult, ReproError> {
    match peek_bundle_op(bundle_zip)?.as_str() {
        "render" => reproduce_render_debug_bundle(
            bundle_zip,
            supplied_deck_bytes,
            running_engine_version,
            force,
        )
        .map(|(m, o)| ReproResult::Render(m, o)),
        "verify" => reproduce_verify_debug_bundle(
            bundle_zip,
            supplied_deck_bytes,
            running_engine_version,
            force,
        )
        .map(|(m, o)| ReproResult::Verify(m, o)),
        other => Err(ReproError::UnsupportedOp(other.to_string())),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use xenon_opc::writer::RawMember;

    fn corpus_path(name: &str) -> std::path::PathBuf {
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("corpus")
            .join("00_smoke")
            .join(name)
    }

    fn read_corpus(name: &str) -> Vec<u8> {
        std::fs::read(corpus_path(name)).expect("read corpus fixture")
    }

    // ---- JSON parser ----

    #[test]
    fn json_parser_round_trips_every_scalar_kind_in_one_nested_object() {
        let text = r#"{"a":1,"b":"hi","c":true,"d":false,"e":null,"nested":{"x":42}}"#;
        let v = parse_json(text).expect("parses");
        assert_eq!(v.get("a").and_then(JsonValue::as_u64), Some(1));
        assert_eq!(v.get("b").and_then(JsonValue::as_str), Some("hi"));
        assert_eq!(v.get("c").and_then(JsonValue::as_bool), Some(true));
        assert_eq!(v.get("d").and_then(JsonValue::as_bool), Some(false));
        assert!(matches!(v.get("e"), Some(JsonValue::Null)));
        assert_eq!(
            v.get("nested")
                .and_then(|n| n.get("x"))
                .and_then(JsonValue::as_u64),
            Some(42)
        );
    }

    #[test]
    fn json_parser_handles_escape_sequences_the_writer_produces() {
        let mut escaped = String::new();
        write_json_string(&mut escaped, "a\"b\\c\nd\te");
        let text = format!(r#"{{"k":{escaped}}}"#);
        let v = parse_json(&text).expect("parses");
        assert_eq!(
            v.get("k").and_then(JsonValue::as_str),
            Some("a\"b\\c\nd\te")
        );
    }

    #[test]
    fn json_object_get_returns_last_value_for_a_duplicate_key() {
        // The overwriting case, not just the filling-an-absent-key case:
        // a document with a genuinely duplicated key must resolve to its
        // *last* occurrence, not silently keep the first.
        let v = parse_json(r#"{"k":1,"k":2}"#).expect("parses");
        assert_eq!(v.get("k").and_then(JsonValue::as_u64), Some(2));
    }

    #[test]
    fn json_parser_rejects_trailing_garbage_and_truncated_objects() {
        assert!(parse_json(r#"{"a":1}extra"#).is_none());
        assert!(parse_json(r#"{"a":1"#).is_none());
        assert!(parse_json(r#"{"a":}"#).is_none());
        assert!(parse_json("").is_none());
    }

    // ---- manifest.json write/read round trip ----

    #[test]
    fn render_manifest_json_key_order_is_exact_for_an_ok_outcome() {
        let json = render_manifest_json(
            "tr_deadbeef",
            "0.1.0",
            "windows-x86_64",
            &RenderBundleOptions {
                slide: Some(2),
                scale: Some("1.5".to_string()),
                format: None,
            },
            &"a".repeat(64),
            true,
            &BundleOutcome::Ok {
                output_sha256: "b".repeat(64),
                output_len: 999,
            },
        );
        // Exact full-string equality (not `.contains()` fragments): pins
        // the whole key order, not just presence of each key somewhere.
        let expected = format!(
            "{{\"bundle_version\":\"bundle-0.1\",\"engine_version\":\"0.1.0\",\
             \"platform\":\"windows-x86_64\",\"trace\":\"tr_deadbeef\",\"op\":\"render\",\
             \"options\":{{\"slide\":2,\"scale\":\"1.5\",\"format\":null}},\
             \"input_sha256\":\"{}\",\"input_included\":true,\
             \"outcome\":{{\"status\":\"ok\",\"output_sha256\":\"{}\",\"output_len\":999}}}}",
            "a".repeat(64),
            "b".repeat(64)
        );
        assert_eq!(json, expected);
    }

    #[test]
    fn render_manifest_json_key_order_is_exact_for_an_error_outcome() {
        let json = render_manifest_json(
            "tr_00000000",
            "0.1.0",
            "linux-x86_64",
            &RenderBundleOptions::default(),
            &"0".repeat(64),
            false,
            &BundleOutcome::Err {
                kind: KIND_SLIDE_INDEX_OUT_OF_RANGE.to_string(),
            },
        );
        let expected = format!(
            "{{\"bundle_version\":\"bundle-0.1\",\"engine_version\":\"0.1.0\",\
             \"platform\":\"linux-x86_64\",\"trace\":\"tr_00000000\",\"op\":\"render\",\
             \"options\":{{\"slide\":null,\"scale\":null,\"format\":null}},\
             \"input_sha256\":\"{}\",\"input_included\":false,\
             \"outcome\":{{\"status\":\"error\",\"kind\":\"slide_index_out_of_range\"}}}}",
            "0".repeat(64)
        );
        assert_eq!(json, expected);
    }

    #[test]
    fn manifest_json_round_trips_through_write_then_parse() {
        let cases = [
            (
                BundleOutcome::Ok {
                    output_sha256: "c".repeat(64),
                    output_len: 123,
                },
                true,
            ),
            (
                BundleOutcome::Err {
                    kind: KIND_RENDER_FAILED.to_string(),
                },
                false,
            ),
        ];
        for (outcome, input_included) in cases {
            let options = RenderBundleOptions {
                slide: Some(7),
                scale: None,
                format: Some("jpeg".to_string()),
            };
            let json = render_manifest_json(
                "tr_abc12345",
                "0.1.0",
                "macos-aarch64",
                &options,
                &"d".repeat(64),
                input_included,
                &outcome,
            );
            let parsed = parse_manifest_json(&json).expect("re-parses");
            assert_eq!(parsed.bundle_version, BUNDLE_FORMAT_VERSION);
            assert_eq!(parsed.engine_version, "0.1.0");
            assert_eq!(parsed.platform, "macos-aarch64");
            assert_eq!(parsed.trace, "tr_abc12345");
            assert_eq!(parsed.op, "render");
            assert_eq!(parsed.options, options);
            assert_eq!(parsed.input_sha256, "d".repeat(64));
            assert_eq!(parsed.input_included, input_included);
            assert_eq!(parsed.outcome, outcome);
        }
    }

    // ---- build_render_debug_bundle: real bundle structure ----

    fn inventory_names(zip: &[u8]) -> Vec<String> {
        read_inventory(zip, &OpcLimits::default())
            .expect("bundle is a valid ZIP")
            .members
            .iter()
            .map(|m| String::from_utf8(m.name_raw.clone()).expect("utf8 member name"))
            .collect()
    }

    fn read_member(zip: &[u8], name: &str) -> Vec<u8> {
        let inventory = read_inventory(zip, &OpcLimits::default()).expect("valid ZIP");
        let entry = inventory
            .members
            .iter()
            .find(|m| m.name_raw == name.as_bytes())
            .unwrap_or_else(|| panic!("member {name} present"));
        read_member_bytes(zip, entry, &OpcLimits::default())
            .expect("member readable")
            .bytes
    }

    #[test]
    fn build_render_debug_bundle_member_order_without_input() {
        let deck = read_corpus("ascii-text.pptx");
        let zip = build_render_debug_bundle(&deck, &RenderBundleOptions::default(), "0.1.0", false)
            .expect("bundle assembles");
        assert_eq!(
            inventory_names(&zip),
            vec![
                "manifest.json",
                "log.ndjson",
                "stage_trace.json",
                "repro.sh"
            ],
            "member order/structure must be exact, and input/ must be \
             genuinely absent (not merely empty) when include_input is false"
        );
    }

    #[test]
    fn build_render_debug_bundle_member_order_with_input() {
        let deck = read_corpus("ascii-text.pptx");
        let zip = build_render_debug_bundle(&deck, &RenderBundleOptions::default(), "0.1.0", true)
            .expect("bundle assembles");
        assert_eq!(
            inventory_names(&zip),
            vec![
                "manifest.json",
                "log.ndjson",
                "stage_trace.json",
                "repro.sh",
                "input/deck.pptx"
            ]
        );
        assert_eq!(
            read_member(&zip, "input/deck.pptx"),
            deck,
            "the bundled input must be byte-identical to the original deck"
        );
    }

    #[test]
    fn build_render_debug_bundle_log_ndjson_has_exactly_one_content_free_line() {
        let deck = read_corpus("ascii-text.pptx");
        let zip = build_render_debug_bundle(&deck, &RenderBundleOptions::default(), "0.1.0", false)
            .expect("bundle assembles");
        let log = String::from_utf8(read_member(&zip, "log.ndjson")).expect("utf8 log");
        let lines: Vec<&str> = log.lines().collect();
        assert_eq!(lines.len(), 1, "{log:?}");
        assert!(lines[0].contains("\"op\":\"render\""));
        assert!(lines[0].contains("\"stage\":\"api.dispatch\""));
        assert!(lines[0].contains("\"dur_us\":"));
        assert!(lines[0].contains("\"code\":0"));
        // This bundle's own log is independent of the process's ambient
        // XENON_LOG-installed subscriber -- proven here by the simple fact
        // that no such subscriber is installed anywhere in this test
        // process at all, yet a line was still captured.
    }

    // ---- stage_trace.json (SPEC-19 OBS-REQ-6, round 4) ----

    /// The stage names a successful single-slide PNG render must produce,
    /// in order. Every one is in `crate::obs::STAGE_VOCABULARY` (SPEC-19's
    /// own Stage tree table) -- asserted below, not assumed.
    const EXPECTED_RENDER_STAGES: &[&str] = &[
        "api.validate",
        "open.container",
        "open.rels",
        "api.resolve",
        "layout.resolve",
        "scene.build",
        "layout.shape",
        "layout.geom",
        "raster.tile",
    ];

    fn stage_trace_of(zip: &[u8]) -> String {
        String::from_utf8(read_member(zip, "stage_trace.json")).expect("utf8 stage trace")
    }

    #[test]
    fn stage_trace_json_records_the_real_pipeline_stages_of_a_real_render() {
        let deck = read_corpus("ascii-text.pptx");
        let zip = build_render_debug_bundle(&deck, &RenderBundleOptions::default(), "0.1.0", false)
            .expect("bundle assembles");
        let text = stage_trace_of(&zip);

        // The stages, in order, exactly -- a real render of a real corpus
        // deck through the real pipeline, not a synthesized trace.
        let stages: Vec<&str> = text
            .match_indices("{\"stage\":\"")
            .map(|(i, m)| {
                let rest = &text[i + m.len()..];
                let end = rest.find('"').unwrap_or(0);
                &rest[..end]
            })
            .collect();
        assert_eq!(stages, EXPECTED_RENDER_STAGES, "{text}");

        // The trace id in the trace is the bundle's own trace id (OBS-REQ-4:
        // "the join key for support without content"), not a second random
        // one -- so a support engineer can join stage_trace.json to
        // log.ndjson and manifest.json.
        let manifest_text = String::from_utf8(read_member(&zip, "manifest.json")).unwrap();
        let manifest = parse_manifest_json(&manifest_text).expect("parses");
        assert!(
            text.contains(&format!("\"trace\":\"{}\"", manifest.trace)),
            "trace id must match the manifest's: {text}"
        );

        // Real counters from the real render, not placeholders.
        assert!(text.contains("\"bytes\":"), "{text}");
        assert!(text.contains("\"parts\":"), "{text}");
        assert!(text.contains("\"shapes\":"), "{text}");
        assert!(text.contains("\"glyphs\":"), "{text}");

        // Every timing is marked nondeterministic, once per stage entry
        // (SPEC-19: "marked nondeterministic:true in the schema so no
        // tooling ever gates on them").
        assert_eq!(
            text.matches("\"nondeterministic\":true").count(),
            EXPECTED_RENDER_STAGES.len(),
            "{text}"
        );
    }

    #[test]
    fn stage_trace_uses_only_spec19_stage_names_and_allowlisted_field_keys() {
        // Runs the real traced render and checks the *collected* trace
        // (not the serialized text) against `crate::obs`'s two closed
        // vocabularies -- OBS-REQ-2's field-key allowlist and SPEC-19's
        // Stage tree. A stage or counter key added later without being
        // added to the reviewed lists fails here.
        let deck = read_corpus("ascii-text.pptx");
        let mut trace = StageTrace::enabled();
        let out = crate::render::render_slide_by_index_traced(&deck, None, None, None, &mut trace);
        assert!(
            out.is_ok(),
            "the corpus deck must render for this to mean anything"
        );
        assert!(!trace.entries().is_empty());
        for entry in trace.entries() {
            assert!(
                crate::obs::is_known_stage(entry.stage),
                "stage {:?} is not in SPEC-19's Stage tree",
                entry.stage
            );
            for (key, _) in &entry.counters {
                assert!(
                    crate::obs::is_allowed_field_key(key),
                    "counter key {key:?} is not in FIELD_KEY_ALLOWLIST"
                );
            }
        }
    }

    #[test]
    fn stage_trace_structure_sha256_is_stable_across_two_renders_of_the_same_deck() {
        // SPEC-19: "The trace is deterministic in structure (same stages,
        // same order) but not in timing values." Two real renders of the
        // same deck must agree on the structural digest; their `dur_us`
        // values are free to differ and are excluded from it.
        let deck = read_corpus("ascii-text.pptx");
        let mut a = StageTrace::enabled();
        let mut b = StageTrace::enabled();
        crate::render::render_slide_by_index_traced(&deck, None, None, None, &mut a)
            .expect("renders");
        crate::render::render_slide_by_index_traced(&deck, None, None, None, &mut b)
            .expect("renders");
        assert_eq!(a.stage_names(), b.stage_names());
        assert_eq!(
            a.structure_sha256("render", "0.1.0"),
            b.structure_sha256("render", "0.1.0"),
            "structure must be stable across runs"
        );
    }

    #[test]
    fn stage_trace_of_a_failed_render_records_the_stages_that_did_run() {
        // A failure bundle is the case bundles exist for (DET-REQ-4): the
        // trace must still be present and must stop exactly where the
        // pipeline stopped, rather than being empty or fabricated.
        let deck = read_corpus("ascii-text.pptx"); // 1 slide
        let zip = build_render_debug_bundle(
            &deck,
            &RenderBundleOptions {
                slide: Some(99),
                scale: None,
                format: None,
            },
            "0.1.0",
            false,
        )
        .expect("bundle assembles even though the captured render failed");
        let text = stage_trace_of(&zip);
        assert!(text.contains("\"stage\":\"api.validate\""), "{text}");
        assert!(text.contains("\"stage\":\"open.container\""), "{text}");
        assert!(text.contains("\"stage\":\"open.rels\""), "{text}");
        assert!(text.contains("\"stage\":\"api.resolve\""), "{text}");
        assert!(
            !text.contains("\"stage\":\"raster.tile\""),
            "the pipeline never reached rasterizing: {text}"
        );
    }

    #[test]
    fn adding_the_stage_trace_member_leaves_the_reproduced_outcome_untouched() {
        // The determinism guard this whole member has to clear: the trace
        // carries wall-clock durations, so it must not be able to make
        // reproduction (which compares BundleOutcome -- a SHA-256 of the
        // *rendered bytes*) flaky. Build twice, reproduce both.
        let deck = read_corpus("ascii-text.pptx");
        let options = RenderBundleOptions::default();
        let zip_a = build_render_debug_bundle(&deck, &options, "0.1.0", true).expect("bundle a");
        let zip_b = build_render_debug_bundle(&deck, &options, "0.1.0", true).expect("bundle b");
        for zip in [&zip_a, &zip_b] {
            let (_, outcome) =
                reproduce_render_debug_bundle(zip, None, "0.1.0", false).expect("reproduces");
            assert_eq!(outcome, ReproOutcome::Identical);
        }
        // ... and the two bundles' *traces* really do differ only in the
        // fields marked nondeterministic: same structural digest.
        let (a, b) = (stage_trace_of(&zip_a), stage_trace_of(&zip_b));
        let digest_of = |t: &str| {
            let i = t.find("\"structure_sha256\":\"").expect("digest present") + 20;
            t[i..i + 64].to_string()
        };
        assert_eq!(digest_of(&a), digest_of(&b));
    }

    #[test]
    fn build_render_debug_bundle_records_an_error_outcome_for_an_out_of_range_slide() {
        let deck = read_corpus("ascii-text.pptx"); // 1 slide
        let zip = build_render_debug_bundle(
            &deck,
            &RenderBundleOptions {
                slide: Some(99),
                scale: None,
                format: None,
            },
            "0.1.0",
            false,
        )
        .expect("bundle assembles even though the captured render failed");
        let manifest_text = String::from_utf8(read_member(&zip, "manifest.json")).unwrap();
        let manifest = parse_manifest_json(&manifest_text).expect("parses");
        assert_eq!(
            manifest.outcome,
            BundleOutcome::Err {
                kind: KIND_SLIDE_INDEX_OUT_OF_RANGE.to_string()
            }
        );
        let log = String::from_utf8(read_member(&zip, "log.ndjson")).unwrap();
        assert!(
            log.contains(&format!(
                "\"code\":{}",
                bundle_error_kind_code(KIND_SLIDE_INDEX_OUT_OF_RANGE)
            )),
            "{log}"
        );
    }

    // ---- reproduce_render_debug_bundle: the create -> reproduce ->
    // identical-outcome round trip (OBS-REQ-8's own acceptance test) ----

    #[test]
    fn round_trip_with_bundled_input_reproduces_an_identical_ok_outcome() {
        let deck = read_corpus("ascii-text.pptx");
        let options = RenderBundleOptions {
            slide: Some(1),
            scale: Some("1.5".to_string()),
            format: None,
        };
        let zip =
            build_render_debug_bundle(&deck, &options, "0.1.0", true).expect("bundle assembles");
        let (manifest, outcome) =
            reproduce_render_debug_bundle(&zip, None, "0.1.0", false).expect("reproduces");
        assert_eq!(outcome, ReproOutcome::Identical);
        assert!(matches!(manifest.outcome, BundleOutcome::Ok { .. }));
    }

    #[test]
    fn round_trip_with_resupplied_input_reproduces_an_identical_ok_outcome() {
        let deck = read_corpus("three-slides.pptx");
        let options = RenderBundleOptions {
            slide: Some(3),
            scale: None,
            format: Some("jpeg".to_string()),
        };
        let zip = build_render_debug_bundle(&deck, &options, "0.1.0", false)
            .expect("bundle assembles (no input bundled)");
        assert!(
            !inventory_names(&zip).contains(&"input/deck.pptx".to_string()),
            "sanity: this bundle really has no bundled input"
        );
        let (_, outcome) = reproduce_render_debug_bundle(&zip, Some(&deck), "0.1.0", false)
            .expect("reproduces given the re-supplied deck");
        assert_eq!(outcome, ReproOutcome::Identical);
    }

    #[test]
    fn round_trip_reproduces_an_identical_error_outcome_for_a_failing_render() {
        // DET-REQ-4: "failure bundles are this format" -- the round trip
        // must hold for a captured *failure*, not only for successes.
        let deck = read_corpus("ascii-text.pptx");
        let options = RenderBundleOptions {
            slide: Some(99),
            scale: None,
            format: None,
        };
        let zip =
            build_render_debug_bundle(&deck, &options, "0.1.0", true).expect("bundle assembles");
        let (_, outcome) =
            reproduce_render_debug_bundle(&zip, None, "0.1.0", false).expect("reproduces");
        assert_eq!(outcome, ReproOutcome::Identical);
    }

    #[test]
    fn reproduce_without_bundled_input_and_without_supplied_bytes_is_missing_input() {
        let deck = read_corpus("ascii-text.pptx");
        let zip = build_render_debug_bundle(&deck, &RenderBundleOptions::default(), "0.1.0", false)
            .expect("bundle assembles");
        let err = reproduce_render_debug_bundle(&zip, None, "0.1.0", false)
            .expect_err("no input anywhere must fail");
        assert!(matches!(err, ReproError::MissingInput), "{err:?}");
    }

    #[test]
    fn reproduce_with_the_wrong_supplied_deck_is_an_input_mismatch() {
        let deck = read_corpus("ascii-text.pptx");
        let wrong_deck = read_corpus("minimal.pptx");
        let zip = build_render_debug_bundle(&deck, &RenderBundleOptions::default(), "0.1.0", false)
            .expect("bundle assembles");
        let err = reproduce_render_debug_bundle(&zip, Some(&wrong_deck), "0.1.0", false)
            .expect_err("a different deck's bytes must not silently substitute");
        assert!(matches!(err, ReproError::InputMismatch), "{err:?}");
    }

    #[test]
    fn reproduce_refuses_an_engine_version_mismatch_unless_forced() {
        let deck = read_corpus("ascii-text.pptx");
        let zip = build_render_debug_bundle(&deck, &RenderBundleOptions::default(), "0.1.0", true)
            .expect("bundle assembles");

        let err = reproduce_render_debug_bundle(&zip, None, "9.9.9", false)
            .expect_err("a differing engine version must refuse without --force");
        assert!(
            matches!(
                &err,
                ReproError::EngineVersionMismatch { bundle, running }
                    if bundle == "0.1.0" && running == "9.9.9"
            ),
            "{err:?}"
        );

        // --force overrides the refusal and the round trip still holds.
        let (_, outcome) =
            reproduce_render_debug_bundle(&zip, None, "9.9.9", true).expect("forced reproduce");
        assert_eq!(outcome, ReproOutcome::Identical);
    }

    #[test]
    fn reproduce_rejects_an_unsupported_bundle_version() {
        // Hand-assembled (not via `build_render_debug_bundle`): a
        // manifest whose own `bundle_version` names a future/foreign
        // schema this reader has never seen.
        let manifest = render_manifest_json(
            "tr_futurexx",
            "0.1.0",
            "windows-x86_64",
            &RenderBundleOptions::default(),
            &"1".repeat(64),
            false,
            &BundleOutcome::Ok {
                output_sha256: "2".repeat(64),
                output_len: 10,
            },
        )
        .replace(
            "\"bundle_version\":\"bundle-0.1\"",
            "\"bundle_version\":\"bundle-9.9\"",
        );
        let members = vec![
            compress_member(MANIFEST_MEMBER.as_bytes().to_vec(), manifest.as_bytes()),
            compress_member(LOG_MEMBER.as_bytes().to_vec(), b""),
            compress_member(REPRO_MEMBER.as_bytes().to_vec(), b""),
        ];
        let zip = write_zip(&members).expect("zip assembles");
        let err = reproduce_render_debug_bundle(&zip, Some(b"whatever"), "0.1.0", false)
            .expect_err("an unrecognized bundle_version must be rejected");
        assert!(
            matches!(&err, ReproError::UnsupportedBundleVersion(v) if v == "bundle-9.9"),
            "{err:?}"
        );
    }

    #[test]
    fn reproduce_detects_a_hand_forged_divergence_between_recorded_and_actual_outcome() {
        // Proves the comparison itself discriminates, independent of any
        // real engine-behavior change: a manifest whose own recorded
        // `output_sha256` is deliberately wrong, wrapped around a real
        // input deck, must come back `Diverged`, not `Identical`.
        let deck = read_corpus("ascii-text.pptx");
        let input_sha256 = {
            let mut hasher = Sha256::new();
            hasher.update(&deck);
            let digest = hasher.finalize();
            let mut s = String::with_capacity(64);
            for b in digest.iter() {
                s.push_str(&format!("{b:02x}"));
            }
            s
        };
        let bogus_outcome = BundleOutcome::Ok {
            output_sha256: "f".repeat(64), // certainly not the real render's hash
            output_len: 1,
        };
        let manifest = render_manifest_json(
            "tr_forgedxx",
            "0.1.0",
            "windows-x86_64",
            &RenderBundleOptions::default(),
            &input_sha256,
            false,
            &bogus_outcome,
        );
        let members: Vec<RawMember> = vec![
            compress_member(MANIFEST_MEMBER.as_bytes().to_vec(), manifest.as_bytes()),
            compress_member(LOG_MEMBER.as_bytes().to_vec(), b""),
            compress_member(REPRO_MEMBER.as_bytes().to_vec(), b""),
        ];
        let zip = write_zip(&members).expect("zip assembles");

        let (manifest, outcome) = reproduce_render_debug_bundle(&zip, Some(&deck), "0.1.0", false)
            .expect("reproduces (the deck itself opens and renders fine)");
        assert_eq!(manifest.outcome, bogus_outcome);
        match outcome {
            ReproOutcome::Diverged { recorded, actual } => {
                assert_eq!(recorded, bogus_outcome);
                assert_ne!(
                    actual, bogus_outcome,
                    "the real render output must not match the forged hash"
                );
                assert!(matches!(actual, BundleOutcome::Ok { .. }));
            }
            ReproOutcome::Identical => panic!("a forged output hash must not compare as identical"),
        }
    }

    #[test]
    fn cli_render_error_kind_gives_every_variant_a_distinct_tag() {
        // Not just "some string comes out" -- six real CliRenderError
        // shapes must map to six distinct, non-empty closed tags (an
        // aliasing bug here would make two different failure modes
        // indistinguishable in every bundle that ever records them).
        let errors: Vec<CliRenderError> = vec![
            CliRenderError::InvalidScale("nope".to_string()),
            CliRenderError::InvalidFormat("nope".to_string()),
            CliRenderError::NoSlideParts,
            CliRenderError::SlideIndexOutOfRange {
                requested: 5,
                available: 1,
            },
            CliRenderError::Render(crate::render::RenderSlideError::PartNotFound),
        ];
        let mut kinds: Vec<&'static str> = errors.iter().map(cli_render_error_kind).collect();
        // The sixth variant, obtained from the actual engine rather than
        // hand-constructed (`PackageError`'s own shape is more naturally
        // produced this way): bytes that are not a ZIP/OPC container at
        // all fail at `Package::open`.
        if let Err(e) = render_slide_by_index(b"not a zip", None, None, None) {
            kinds.push(cli_render_error_kind(&e));
        }
        let mut sorted = kinds.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(
            sorted.len(),
            kinds.len(),
            "every CliRenderError shape must map to a distinct kind: {kinds:?}"
        );
        for k in &kinds {
            assert!(!k.is_empty());
        }
    }

    // ==================== verify op (round 3) ====================

    #[test]
    fn verify_manifest_json_key_order_is_exact_for_an_ok_outcome() {
        let json = render_verify_manifest_json(
            "tr_deadbeef",
            "0.1.0",
            "windows-x86_64",
            &"a".repeat(64),
            true,
            &VerifyOutcome::Ok {
                report_sha256: "b".repeat(64),
                errors: 1,
                warnings: 2,
                infos: 3,
            },
        );
        let expected = format!(
            "{{\"bundle_version\":\"bundle-0.1\",\"engine_version\":\"0.1.0\",\
             \"platform\":\"windows-x86_64\",\"trace\":\"tr_deadbeef\",\"op\":\"verify\",\
             \"options\":{{}},\"input_sha256\":\"{}\",\"input_included\":true,\
             \"outcome\":{{\"status\":\"ok\",\"report_sha256\":\"{}\",\"errors\":1,\
             \"warnings\":2,\"infos\":3}}}}",
            "a".repeat(64),
            "b".repeat(64)
        );
        assert_eq!(json, expected);
    }

    #[test]
    fn verify_manifest_json_key_order_is_exact_for_an_error_outcome() {
        let json = render_verify_manifest_json(
            "tr_00000000",
            "0.1.0",
            "linux-x86_64",
            &"0".repeat(64),
            false,
            &VerifyOutcome::Err {
                kind: "E_NOT_OPC".to_string(),
            },
        );
        let expected = format!(
            "{{\"bundle_version\":\"bundle-0.1\",\"engine_version\":\"0.1.0\",\
             \"platform\":\"linux-x86_64\",\"trace\":\"tr_00000000\",\"op\":\"verify\",\
             \"options\":{{}},\"input_sha256\":\"{}\",\"input_included\":false,\
             \"outcome\":{{\"status\":\"error\",\"kind\":\"E_NOT_OPC\"}}}}",
            "0".repeat(64)
        );
        assert_eq!(json, expected);
    }

    #[test]
    fn verify_manifest_json_round_trips_through_write_then_parse() {
        let cases = [
            (
                VerifyOutcome::Ok {
                    report_sha256: "c".repeat(64),
                    errors: 4,
                    warnings: 0,
                    infos: 9,
                },
                true,
            ),
            (
                VerifyOutcome::Err {
                    kind: "E_INTERNAL".to_string(),
                },
                false,
            ),
        ];
        for (outcome, input_included) in cases {
            let json = render_verify_manifest_json(
                "tr_abc12345",
                "0.1.0",
                "macos-aarch64",
                &"d".repeat(64),
                input_included,
                &outcome,
            );
            let parsed = parse_verify_manifest_json(&json).expect("re-parses");
            assert_eq!(parsed.bundle_version, BUNDLE_FORMAT_VERSION);
            assert_eq!(parsed.engine_version, "0.1.0");
            assert_eq!(parsed.platform, "macos-aarch64");
            assert_eq!(parsed.trace, "tr_abc12345");
            assert_eq!(parsed.op, "verify");
            assert_eq!(parsed.input_sha256, "d".repeat(64));
            assert_eq!(parsed.input_included, input_included);
            assert_eq!(parsed.outcome, outcome);
        }
    }

    #[test]
    fn build_verify_debug_bundle_member_order_without_input() {
        let deck = read_corpus("ascii-text.pptx");
        let zip = build_verify_debug_bundle(&deck, "0.1.0", false).expect("bundle assembles");
        assert_eq!(
            inventory_names(&zip),
            vec!["manifest.json", "log.ndjson", "report.json", "repro.sh"],
            "a successful verify must produce report.json, in this exact order, \
             with input/ genuinely absent"
        );
    }

    #[test]
    fn build_verify_debug_bundle_member_order_with_input() {
        let deck = read_corpus("ascii-text.pptx");
        let zip = build_verify_debug_bundle(&deck, "0.1.0", true).expect("bundle assembles");
        assert_eq!(
            inventory_names(&zip),
            vec![
                "manifest.json",
                "log.ndjson",
                "report.json",
                "repro.sh",
                "input/deck.pptx"
            ]
        );
        assert_eq!(read_member(&zip, "input/deck.pptx"), deck);
    }

    /// The headline proof this round adds: the bundle's own `report.json`
    /// member is byte-for-byte the real `verify_document` output, not a
    /// fabricated stand-in -- for two different real corpus fixtures (one
    /// single-slide, one three-slide), so this isn't just an artifact of
    /// one particular deck's report happening to be trivially short.
    #[test]
    fn build_verify_debug_bundle_report_json_is_byte_identical_to_verify_document_output() {
        for fixture in ["ascii-text.pptx", "three-slides.pptx"] {
            let deck = read_corpus(fixture);
            let zip = build_verify_debug_bundle(&deck, "0.1.0", false)
                .unwrap_or_else(|e| panic!("bundle assembles for {fixture}: {e}"));
            let bundled_report =
                String::from_utf8(read_member(&zip, "report.json")).expect("utf8 report.json");
            let direct_report = verify_document(&deck)
                .unwrap_or_else(|e| panic!("verify_document succeeds for {fixture}: {e:?}"))
                .to_json_string();
            assert_eq!(
                bundled_report, direct_report,
                "bundle's report.json must be byte-identical to a direct \
                 verify_document(...).to_json_string() call for {fixture}"
            );
        }
    }

    #[test]
    fn build_verify_debug_bundle_omits_report_json_for_a_failed_verify() {
        let deck = b"this is not a zip file at all, just text".to_vec();
        let zip = build_verify_debug_bundle(&deck, "0.1.0", false)
            .expect("bundle assembles even though the captured verify failed");
        assert_eq!(
            inventory_names(&zip),
            vec!["manifest.json", "log.ndjson", "repro.sh"],
            "a failed verify has no Report to write -- report.json must be \
             genuinely absent, not present-but-empty"
        );
        let manifest_text = String::from_utf8(read_member(&zip, "manifest.json")).unwrap();
        let manifest = parse_verify_manifest_json(&manifest_text).expect("parses");
        assert_eq!(
            manifest.outcome,
            VerifyOutcome::Err {
                kind: "E_NOT_OPC".to_string()
            }
        );
    }

    #[test]
    fn build_verify_debug_bundle_log_ndjson_has_exactly_one_content_free_verify_line() {
        let deck = read_corpus("ascii-text.pptx");
        let zip = build_verify_debug_bundle(&deck, "0.1.0", false).expect("bundle assembles");
        let log = String::from_utf8(read_member(&zip, "log.ndjson")).expect("utf8 log");
        let lines: Vec<&str> = log.lines().collect();
        assert_eq!(lines.len(), 1, "{log:?}");
        assert!(lines[0].contains("\"op\":\"verify\""));
        assert!(lines[0].contains("\"stage\":\"api.dispatch\""));
        assert!(lines[0].contains("\"dur_us\":"));
        assert!(lines[0].contains("\"code\":0"));
    }

    #[test]
    fn round_trip_verify_bundle_with_bundled_input_reproduces_an_identical_report() {
        let deck = read_corpus("three-slides.pptx");
        let zip = build_verify_debug_bundle(&deck, "0.1.0", true).expect("bundle assembles");
        let (manifest, outcome) =
            reproduce_verify_debug_bundle(&zip, None, "0.1.0", false).expect("reproduces");
        assert_eq!(outcome, VerifyReproOutcome::Identical);
        assert!(matches!(manifest.outcome, VerifyOutcome::Ok { .. }));
    }

    #[test]
    fn round_trip_verify_bundle_with_resupplied_input_reproduces_an_identical_report() {
        let deck = read_corpus("ascii-text.pptx");
        let zip = build_verify_debug_bundle(&deck, "0.1.0", false)
            .expect("bundle assembles (no input bundled)");
        assert!(!inventory_names(&zip).contains(&"input/deck.pptx".to_string()));
        let (_, outcome) = reproduce_verify_debug_bundle(&zip, Some(&deck), "0.1.0", false)
            .expect("reproduces given the re-supplied deck");
        assert_eq!(outcome, VerifyReproOutcome::Identical);
    }

    #[test]
    fn round_trip_verify_bundle_reproduces_an_identical_error_outcome_for_a_failing_verify() {
        let deck = b"still not a zip file".to_vec();
        let zip = build_verify_debug_bundle(&deck, "0.1.0", true).expect("bundle assembles");
        let (_, outcome) =
            reproduce_verify_debug_bundle(&zip, None, "0.1.0", false).expect("reproduces");
        assert_eq!(outcome, VerifyReproOutcome::Identical);
    }

    #[test]
    fn reproduce_verify_bundle_without_bundled_input_and_without_supplied_bytes_is_missing_input() {
        let deck = read_corpus("ascii-text.pptx");
        let zip = build_verify_debug_bundle(&deck, "0.1.0", false).expect("bundle assembles");
        let err = reproduce_verify_debug_bundle(&zip, None, "0.1.0", false)
            .expect_err("no input anywhere must fail");
        assert!(matches!(err, ReproError::MissingInput), "{err:?}");
    }

    #[test]
    fn reproduce_verify_bundle_with_the_wrong_supplied_deck_is_an_input_mismatch() {
        let deck = read_corpus("ascii-text.pptx");
        let wrong_deck = read_corpus("minimal.pptx");
        let zip = build_verify_debug_bundle(&deck, "0.1.0", false).expect("bundle assembles");
        let err = reproduce_verify_debug_bundle(&zip, Some(&wrong_deck), "0.1.0", false)
            .expect_err("a different deck's bytes must not silently substitute");
        assert!(matches!(err, ReproError::InputMismatch), "{err:?}");
    }

    #[test]
    fn reproduce_verify_bundle_refuses_an_engine_version_mismatch_unless_forced() {
        let deck = read_corpus("ascii-text.pptx");
        let zip = build_verify_debug_bundle(&deck, "0.1.0", true).expect("bundle assembles");

        let err = reproduce_verify_debug_bundle(&zip, None, "9.9.9", false)
            .expect_err("a differing engine version must refuse without --force");
        assert!(
            matches!(
                &err,
                ReproError::EngineVersionMismatch { bundle, running }
                    if bundle == "0.1.0" && running == "9.9.9"
            ),
            "{err:?}"
        );

        let (_, outcome) =
            reproduce_verify_debug_bundle(&zip, None, "9.9.9", true).expect("forced reproduce");
        assert_eq!(outcome, VerifyReproOutcome::Identical);
    }

    #[test]
    fn reproduce_verify_bundle_detects_a_hand_forged_divergence_in_the_report_hash() {
        // Proves the comparison itself discriminates: a manifest whose own
        // recorded `report_sha256` is deliberately wrong, wrapped around a
        // real input deck and a real (separately bundled) report.json,
        // must come back `Diverged`, not `Identical`.
        let deck = read_corpus("ascii-text.pptx");
        let real_report = verify_document(&deck)
            .expect("verify succeeds")
            .to_json_string();
        let input_sha256 = sha256_hex_owned(&deck);

        let bogus_outcome = VerifyOutcome::Ok {
            report_sha256: "f".repeat(64), // certainly not the real report's hash
            errors: 0,
            warnings: 0,
            infos: 0,
        };
        let manifest = render_verify_manifest_json(
            "tr_forgedxx",
            "0.1.0",
            "windows-x86_64",
            &input_sha256,
            false,
            &bogus_outcome,
        );
        let members: Vec<RawMember> = vec![
            compress_member(MANIFEST_MEMBER.as_bytes().to_vec(), manifest.as_bytes()),
            compress_member(LOG_MEMBER.as_bytes().to_vec(), b""),
            compress_member(REPORT_MEMBER.as_bytes().to_vec(), real_report.as_bytes()),
            compress_member(REPRO_MEMBER.as_bytes().to_vec(), b""),
        ];
        let zip = write_zip(&members).expect("zip assembles");

        let (manifest, outcome) = reproduce_verify_debug_bundle(&zip, Some(&deck), "0.1.0", false)
            .expect("reproduces (the deck itself opens and verifies fine)");
        assert_eq!(manifest.outcome, bogus_outcome);
        match outcome {
            VerifyReproOutcome::Diverged { recorded, actual } => {
                assert_eq!(recorded, bogus_outcome);
                assert_ne!(
                    actual, bogus_outcome,
                    "the real report hash must not match the forged one"
                );
                assert!(matches!(actual, VerifyOutcome::Ok { .. }));
            }
            VerifyReproOutcome::Identical => {
                panic!("a forged report hash must not compare as identical")
            }
        }
    }

    #[test]
    fn reproduce_verify_bundle_rejects_an_unsupported_bundle_version() {
        let manifest = render_verify_manifest_json(
            "tr_futurexx",
            "0.1.0",
            "windows-x86_64",
            &"1".repeat(64),
            false,
            &VerifyOutcome::Ok {
                report_sha256: "2".repeat(64),
                errors: 0,
                warnings: 0,
                infos: 0,
            },
        )
        .replace(
            "\"bundle_version\":\"bundle-0.1\"",
            "\"bundle_version\":\"bundle-9.9\"",
        );
        let members = vec![
            compress_member(MANIFEST_MEMBER.as_bytes().to_vec(), manifest.as_bytes()),
            compress_member(LOG_MEMBER.as_bytes().to_vec(), b""),
            compress_member(REPRO_MEMBER.as_bytes().to_vec(), b""),
        ];
        let zip = write_zip(&members).expect("zip assembles");
        let err = reproduce_verify_debug_bundle(&zip, Some(b"whatever"), "0.1.0", false)
            .expect_err("an unrecognized bundle_version must be rejected");
        assert!(
            matches!(&err, ReproError::UnsupportedBundleVersion(v) if v == "bundle-9.9"),
            "{err:?}"
        );
    }

    // ---- reproduce_debug_bundle: op-dispatch ----

    #[test]
    fn reproduce_debug_bundle_dispatches_a_verify_bundle_to_the_verify_path() {
        let deck = read_corpus("ascii-text.pptx");
        let zip = build_verify_debug_bundle(&deck, "0.1.0", true).expect("bundle assembles");
        let result =
            reproduce_debug_bundle(&zip, None, "0.1.0", false).expect("dispatches and reproduces");
        match result {
            ReproResult::Verify(_, VerifyReproOutcome::Identical) => {}
            other => panic!("expected ReproResult::Verify(.., Identical), got {other:?}"),
        }
    }

    #[test]
    fn reproduce_debug_bundle_dispatches_a_render_bundle_to_the_render_path() {
        // Regression guard: introducing generic dispatch must not change
        // how an existing render-op bundle reproduces.
        let deck = read_corpus("ascii-text.pptx");
        let zip = build_render_debug_bundle(&deck, &RenderBundleOptions::default(), "0.1.0", true)
            .expect("bundle assembles");
        let result =
            reproduce_debug_bundle(&zip, None, "0.1.0", false).expect("dispatches and reproduces");
        match result {
            ReproResult::Render(_, ReproOutcome::Identical) => {}
            other => panic!("expected ReproResult::Render(.., Identical), got {other:?}"),
        }
    }

    #[test]
    fn reproduce_debug_bundle_rejects_an_unrecognized_op() {
        let manifest = render_verify_manifest_json(
            "tr_weirdop1",
            "0.1.0",
            "windows-x86_64",
            &"3".repeat(64),
            false,
            &VerifyOutcome::Ok {
                report_sha256: "4".repeat(64),
                errors: 0,
                warnings: 0,
                infos: 0,
            },
        )
        .replace("\"op\":\"verify\"", "\"op\":\"timeline\"");
        let members = vec![
            compress_member(MANIFEST_MEMBER.as_bytes().to_vec(), manifest.as_bytes()),
            compress_member(LOG_MEMBER.as_bytes().to_vec(), b""),
            compress_member(REPRO_MEMBER.as_bytes().to_vec(), b""),
        ];
        let zip = write_zip(&members).expect("zip assembles");
        let err = reproduce_debug_bundle(&zip, Some(b"whatever"), "0.1.0", false)
            .expect_err("an unrecognized op must be rejected, not silently mis-dispatched");
        assert!(
            matches!(&err, ReproError::UnsupportedOp(op) if op == "timeline"),
            "{err:?}"
        );
    }
}
