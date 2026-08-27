//! SPEC-15 OOXML Feature Coverage Matrix: the machine grid's reader +
//! self-consistency checks (OOXML-REQ-1..5, "Grid machine format" /
//! "Grid semantics (expanded)").
//!
//! This module is the tiny opening corner of the "coverage scanner
//! (infrastructure)" section describes, not that scanner in full (there is
//! no build-time dispatch-table inventory pass here, and no CI wiring) --
//! it gives the checked-in grid (`tools/coverage-grid.json`) a real parser
//! and the four checks the spec text states as load-bearing:
//!
//! 1. [`validate_schema`] -- the literal CI-validation rules from SPEC-15's
//!    "Grid machine format" section (state enum; `delta` non-null iff
//!    state == A; `fixtures` non-empty for M and A) plus OOXML-REQ-5's
//!    fixture-gap bookkeeping rule and this file's own `handler`
//!    extension's iff-Modeled rule.
//! 2. [`check_handlers_exist`] -- every Modeled row's `handler` must name a
//!    real `crate::module::item` path; this scans the named crate's `src/`
//!    tree (plain text, the same posture `xenon-core`'s
//!    `layer_check.rs` uses for `Cargo.toml`, chosen for the identical
//!    reason: parsing real Rust syntax would need a parser crate, which
//!    needs its own ARCH-REQ-18 intake first) for a declaration of that
//!    identifier. This is an existence check, not a location check: it
//!    does not verify the identifier lives in the exact module segment the
//!    handler string names, only that it is declared *somewhere* under
//!    that crate's `src/`.
//! 3. [`check_fixtures_exist`] -- every fixture id a row cites must resolve
//!    to a real, manifest-registered corpus fixture (`corpus/<id>.manifest.json`
//!    whose own `"id"` field echoes the same string) -- OOXML-REQ-5's
//!    "you cannot claim what you do not test", made mechanical.
//! 4. [`check_emitted_diagnostics`] -- OOXML-REQ-4's diagnostics binding:
//!    a Preserved-opaque/Approximated row that names a diagnostic class
//!    must actually see that class emitted when its fixture runs ("a
//!    family emitting nothing where the grid requires a diagnostic is a
//!    defect"). This is the only one of the four that judges *runtime
//!    behavior* rather than static existence -- checks 1-3 all confirm
//!    that a symbol or a file exists, which a row can satisfy while still
//!    lying about what the engine does.
//!
//! **Scope boundary on check 4, stated up front because it is the whole
//! reason this file can host that check at all**: [`check_emitted_diagnostics`]
//! is a pure function over [`FixtureEmission`] records a *caller* supplies.
//! Nothing here opens a `.pptx` or runs a pipeline, and nothing here can:
//! this crate's entire dependency edge set is `xenon-layout` + `sha2` (its
//! own `Cargo.toml`), so it cannot read an OPC package itself -- see
//! [`OOXML_REQ_4_UNWIRED_PRODUCER`] for exactly that boundary. This
//! paragraph used to stop there, describing a caller-supplied producer as
//! purely hypothetical ("wiring it belongs in `xenon-core`'s own test
//! tier ... until then ... no verdict ... rather than a green tick for
//! any row nobody supplied a real run for") -- that was true when
//! written and is no longer the whole story, corrected here rather than
//! left to mislead the next reader.
//!
//! **What is actually true today, for each of the four P/A rows that
//! currently claim a diagnostic class**
//! (`crates/xenon-verify/tests/coverage_grid_diag_binding.rs`'s own
//! `exactly_four_real_p_or_a_rows_claim_a_diagnostic_class_today` pins the
//! set and tracks it as the grid grows): one row,
//! `animation-timing-and-transitions`, now *does* have a real
//! corpus-running producer, one layer up, exactly where this module said
//! it belonged --
//! `crates/xenon-core/tests/coverage_grid_diag_binding_e2e.rs` opens both
//! of the row's real fixtures through `Engine::open` +
//! `Engine::compile_timeline`, builds a [`FixtureEmission`] from each
//! run's real IR JSON, and hands both to this module's own
//! [`check_emitted_diagnostics`] -- which reports the row `verified`, not
//! `not_observed`, proven against real pipeline output, not a hand-typed
//! record. The other three claim-bearing rows
//! (`graphicframe-internals-tables-charts-smartart-diagrams-ole`,
//! `raster-image-decode-png-jpeg-gif`,
//! `metafile-emf-wmf-placeholder-poster`) are genuinely still
//! `not_observed`, but not for the reason this paragraph used to give:
//! each cites `fixtures: []` in the checked-in grid today (their own
//! `diag` prose says so directly -- "not yet corpus-run through this
//! grid's own OOXML-REQ-4 cross-check") because no corpus fixture is
//! registered for them yet, a fixture-gap the grid itself already
//! discloses (OOXML-REQ-5's own bookkeeping), not a missing test-tier
//! wiring effort like the one this comment used to describe as the
//! single open item.
//!
//! No third-party JSON crate is used (an addition would need its own
//! dependency-intake doc first, ARCH-REQ-18); [`JsonValue`] is a small
//! hand-rolled parser scoped to exactly what this grid's schema needs,
//! same posture as `layer_check.rs`'s hand-rolled TOML dependency scan.

use std::fs;
use std::path::Path;

use crate::diagnostic::Diagnostic;

// ---------------------------------------------------------------------
// Minimal JSON value model + parser
// ---------------------------------------------------------------------

/// A parsed JSON value. Objects keep insertion order (including any
/// duplicate keys) rather than de-duplicating at parse time -- lookups
/// via [`JsonValue::get`] apply standard JSON "last value for a repeated
/// key wins" semantics on top of that, so overwrite behavior is
/// observable and testable rather than baked silently into the parser.
#[derive(Debug, Clone, PartialEq)]
pub enum JsonValue {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<JsonValue>),
    Obj(Vec<(String, JsonValue)>),
}

impl JsonValue {
    /// Object field lookup with last-write-wins semantics on duplicate
    /// keys (standard JSON behavior; RFC 8259 leaves it implementation
    /// defined, and "last wins" is the common reading this parser takes
    /// deliberately, not by accident of iteration order).
    pub fn get(&self, key: &str) -> Option<&JsonValue> {
        match self {
            JsonValue::Obj(fields) => fields.iter().rev().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            JsonValue::Str(s) => Some(s.as_str()),
            _ => None,
        }
    }

    pub fn as_array(&self) -> Option<&[JsonValue]> {
        match self {
            JsonValue::Arr(items) => Some(items.as_slice()),
            _ => None,
        }
    }

    pub fn is_null(&self) -> bool {
        matches!(self, JsonValue::Null)
    }
}

struct JsonParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> JsonParser<'a> {
    fn new(text: &'a str) -> Self {
        JsonParser {
            bytes: text.as_bytes(),
            pos: 0,
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn bump(&mut self) -> Option<u8> {
        let b = self.peek()?;
        self.pos += 1;
        Some(b)
    }

    fn skip_ws(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\r' | b'\n')) {
            self.pos += 1;
        }
    }

    fn expect(&mut self, b: u8) -> Result<(), String> {
        match self.bump() {
            Some(c) if c == b => Ok(()),
            Some(c) => Err(format!(
                "expected '{}' at byte {}, found '{}'",
                b as char,
                self.pos - 1,
                c as char
            )),
            None => Err(format!("expected '{}', found end of input", b as char)),
        }
    }

    fn parse_value(&mut self) -> Result<JsonValue, String> {
        self.skip_ws();
        match self.peek() {
            Some(b'{') => self.parse_object(),
            Some(b'[') => self.parse_array(),
            Some(b'"') => Ok(JsonValue::Str(self.parse_string()?)),
            Some(b't') => self.parse_literal("true", JsonValue::Bool(true)),
            Some(b'f') => self.parse_literal("false", JsonValue::Bool(false)),
            Some(b'n') => self.parse_literal("null", JsonValue::Null),
            Some(c) if c == b'-' || c.is_ascii_digit() => self.parse_number(),
            Some(c) => Err(format!("unexpected byte '{}' at {}", c as char, self.pos)),
            None => Err("unexpected end of input while parsing a value".to_string()),
        }
    }

    fn parse_literal(&mut self, lit: &str, value: JsonValue) -> Result<JsonValue, String> {
        let end = self.pos + lit.len();
        if end <= self.bytes.len() && &self.bytes[self.pos..end] == lit.as_bytes() {
            self.pos = end;
            Ok(value)
        } else {
            Err(format!("expected literal {lit:?} at byte {}", self.pos))
        }
    }

    fn parse_number(&mut self) -> Result<JsonValue, String> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        while matches!(self.peek(), Some(c) if c.is_ascii_digit()) {
            self.pos += 1;
        }
        if self.peek() == Some(b'.') {
            self.pos += 1;
            while matches!(self.peek(), Some(c) if c.is_ascii_digit()) {
                self.pos += 1;
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            while matches!(self.peek(), Some(c) if c.is_ascii_digit()) {
                self.pos += 1;
            }
        }
        let slice = std::str::from_utf8(&self.bytes[start..self.pos])
            .map_err(|e| format!("non-UTF8 number literal: {e}"))?;
        slice
            .parse::<f64>()
            .map(JsonValue::Num)
            .map_err(|e| format!("invalid number {slice:?}: {e}"))
    }

    fn parse_string(&mut self) -> Result<String, String> {
        self.expect(b'"')?;
        let mut out = String::new();
        loop {
            match self.bump() {
                None => return Err("unterminated string literal".to_string()),
                Some(b'"') => return Ok(out),
                Some(b'\\') => match self.bump() {
                    Some(b'"') => out.push('"'),
                    Some(b'\\') => out.push('\\'),
                    Some(b'/') => out.push('/'),
                    Some(b'n') => out.push('\n'),
                    Some(b't') => out.push('\t'),
                    Some(b'r') => out.push('\r'),
                    Some(b'b') => out.push('\u{8}'),
                    Some(b'f') => out.push('\u{c}'),
                    Some(b'u') => {
                        let mut code: u32 = 0;
                        for _ in 0..4 {
                            let d = self.bump().ok_or("truncated \\u escape")?;
                            let digit = (d as char)
                                .to_digit(16)
                                .ok_or_else(|| format!("invalid hex digit '{}'", d as char))?;
                            code = code * 16 + digit;
                        }
                        out.push(char::from_u32(code).unwrap_or('\u{FFFD}'));
                    }
                    Some(other) => {
                        return Err(format!("invalid escape '\\{}'", other as char));
                    }
                    None => return Err("truncated escape at end of input".to_string()),
                },
                Some(b) => {
                    // Re-decode as UTF-8: find how many continuation bytes
                    // this leading byte implies and copy them verbatim.
                    let len = if b < 0x80 {
                        1
                    } else if b >> 5 == 0b110 {
                        2
                    } else if b >> 4 == 0b1110 {
                        3
                    } else if b >> 3 == 0b11110 {
                        4
                    } else {
                        return Err(format!("invalid UTF-8 lead byte 0x{b:02x}"));
                    };
                    let start = self.pos - 1;
                    let end = start + len;
                    if end > self.bytes.len() {
                        return Err("truncated UTF-8 sequence in string".to_string());
                    }
                    let chunk = std::str::from_utf8(&self.bytes[start..end])
                        .map_err(|e| format!("invalid UTF-8 in string: {e}"))?;
                    out.push_str(chunk);
                    self.pos = end;
                }
            }
        }
    }

    fn parse_array(&mut self) -> Result<JsonValue, String> {
        self.expect(b'[')?;
        let mut items = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(JsonValue::Arr(items));
        }
        loop {
            let v = self.parse_value()?;
            items.push(v);
            self.skip_ws();
            match self.bump() {
                Some(b',') => {
                    self.skip_ws();
                    continue;
                }
                Some(b']') => return Ok(JsonValue::Arr(items)),
                Some(c) => {
                    return Err(format!(
                        "expected ',' or ']' in array, found '{}'",
                        c as char
                    ))
                }
                None => return Err("unterminated array".to_string()),
            }
        }
    }

    fn parse_object(&mut self) -> Result<JsonValue, String> {
        self.expect(b'{')?;
        let mut fields = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Ok(JsonValue::Obj(fields));
        }
        loop {
            self.skip_ws();
            let key = self.parse_string()?;
            self.skip_ws();
            self.expect(b':')?;
            let value = self.parse_value()?;
            fields.push((key, value));
            self.skip_ws();
            match self.bump() {
                Some(b',') => continue,
                Some(b'}') => return Ok(JsonValue::Obj(fields)),
                Some(c) => {
                    return Err(format!(
                        "expected ',' or '}}' in object, found '{}'",
                        c as char
                    ))
                }
                None => return Err("unterminated object".to_string()),
            }
        }
    }
}

/// Parse a complete JSON document (trailing whitespace only after the
/// root value; anything else is a parse error -- fails closed rather than
/// silently ignoring trailing garbage).
pub fn parse_json(text: &str) -> Result<JsonValue, String> {
    let mut p = JsonParser::new(text);
    let v = p.parse_value()?;
    p.skip_ws();
    if p.pos != p.bytes.len() {
        return Err(format!(
            "trailing content after root value at byte {}",
            p.pos
        ));
    }
    Ok(v)
}

// ---------------------------------------------------------------------
// Grid domain model
// ---------------------------------------------------------------------

/// Coverage state (SPEC-15 section 1, "Coverage states (normative
/// vocabulary)").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Modeled,
    Preserved,
    Approximated,
    Unsupported,
    Rejected,
}

impl State {
    pub fn parse(code: &str) -> Option<State> {
        match code {
            "M" => Some(State::Modeled),
            "P" => Some(State::Preserved),
            "A" => Some(State::Approximated),
            "U" => Some(State::Unsupported),
            "R" => Some(State::Rejected),
            _ => None,
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            State::Modeled => "M",
            State::Preserved => "P",
            State::Approximated => "A",
            State::Unsupported => "U",
            State::Rejected => "R",
        }
    }
}

/// One row of the coverage grid (`tools/coverage-grid.json`'s schema; see
/// this module's own doc comment and that file's `schema_notes` field).
#[derive(Debug, Clone)]
pub struct GridRow {
    pub row: String,
    pub family: String,
    pub state: State,
    pub since: String,
    pub owner: String,
    pub phase: String,
    pub diag: String,
    pub fixtures: Vec<String>,
    pub attr_mask_present: bool,
    pub delta: Option<String>,
    pub ppt_notes: Vec<String>,
    pub tickets: Vec<String>,
    pub handler: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Grid {
    pub coverage_version: String,
    pub rows: Vec<GridRow>,
}

fn str_field(obj: &JsonValue, key: &str, row_ctx: &str) -> Result<String, String> {
    obj.get(key)
        .and_then(JsonValue::as_str)
        .map(str::to_string)
        .ok_or_else(|| format!("row {row_ctx:?}: missing or non-string field {key:?}"))
}

fn str_array_field(obj: &JsonValue, key: &str, row_ctx: &str) -> Result<Vec<String>, String> {
    let arr = obj
        .get(key)
        .and_then(JsonValue::as_array)
        .ok_or_else(|| format!("row {row_ctx:?}: missing or non-array field {key:?}"))?;
    arr.iter()
        .map(|v| {
            v.as_str()
                .map(str::to_string)
                .ok_or_else(|| format!("row {row_ctx:?}: field {key:?} has a non-string element"))
        })
        .collect()
}

fn opt_str_field(obj: &JsonValue, key: &str) -> Option<String> {
    match obj.get(key) {
        None | Some(JsonValue::Null) => None,
        Some(v) => v.as_str().map(str::to_string),
    }
}

/// Parse the full grid document (top-level `coverage_version` + `rows`).
/// Row order is preserved exactly as authored in the JSON array -- callers
/// relying on `Grid::rows`' iteration order (e.g. a future prose-table
/// regenerator) get the file's real order, not an incidentally-sorted one.
pub fn parse_grid(text: &str) -> Result<Grid, String> {
    let root = parse_json(text)?;
    let coverage_version = str_field(&root, "coverage_version", "<root>")?;
    let rows_val = root
        .get("rows")
        .and_then(JsonValue::as_array)
        .ok_or("missing top-level \"rows\" array")?;

    let mut rows = Vec::with_capacity(rows_val.len());
    for (idx, row_json) in rows_val.iter().enumerate() {
        let row = str_field(row_json, "row", &format!("#{idx}"))?;
        let state_code = str_field(row_json, "state", &row)?;
        let state = State::parse(&state_code).ok_or_else(|| {
            format!("row {row:?}: invalid state code {state_code:?} (want one of M/P/A/U/R)")
        })?;
        let attr_mask_present = !row_json
            .get("attr_mask")
            .map(JsonValue::is_null)
            .unwrap_or(true);
        rows.push(GridRow {
            family: str_field(row_json, "family", &row)?,
            since: str_field(row_json, "since", &row)?,
            owner: str_field(row_json, "owner", &row)?,
            phase: str_field(row_json, "phase", &row)?,
            diag: str_field(row_json, "diag", &row)?,
            fixtures: str_array_field(row_json, "fixtures", &row)?,
            attr_mask_present,
            delta: opt_str_field(row_json, "delta"),
            ppt_notes: str_array_field(row_json, "ppt_notes", &row)?,
            tickets: str_array_field(row_json, "tickets", &row)?,
            handler: opt_str_field(row_json, "handler"),
            row,
            state,
        });
    }

    Ok(Grid {
        coverage_version,
        rows,
    })
}

// ---------------------------------------------------------------------
// Consistency checks
// ---------------------------------------------------------------------

/// SPEC-15 "Grid machine format" CI-validation rules, plus this project's
/// own `handler` extension rule and OOXML-REQ-5's fixture-gap bookkeeping.
/// Returns one human-readable violation string per problem found; an
/// empty vec means the grid is schema-valid.
pub fn validate_schema(grid: &Grid) -> Vec<String> {
    let mut violations = Vec::new();
    let mut seen_rows: Vec<&str> = Vec::new();

    for r in &grid.rows {
        if seen_rows.contains(&r.row.as_str()) {
            violations.push(format!("duplicate row id {:?}", r.row));
        }
        seen_rows.push(&r.row);

        // "delta non-null iff A"
        match (r.state, &r.delta) {
            (State::Approximated, None) => {
                violations.push(format!(
                    "row {:?}: state A requires a non-null delta",
                    r.row
                ));
            }
            (s, Some(_)) if s != State::Approximated => {
                violations.push(format!(
                    "row {:?}: delta must be null unless state == A (state is {})",
                    r.row,
                    s.code()
                ));
            }
            _ => {}
        }

        // "fixtures non-empty for M and A"
        if matches!(r.state, State::Modeled | State::Approximated) && r.fixtures.is_empty() {
            violations.push(format!(
                "row {:?}: state {} requires >=1 fixture (OOXML-REQ-5)",
                r.row,
                r.state.code()
            ));
        }

        // This file's own `handler` rule: required iff Modeled.
        match (r.state, &r.handler) {
            (State::Modeled, None) => {
                violations.push(format!(
                    "row {:?}: state M requires a non-null handler naming the real backing symbol",
                    r.row
                ));
            }
            (s, Some(_)) if s != State::Modeled => {
                violations.push(format!(
                    "row {:?}: handler must be null unless state == M (state is {})",
                    r.row,
                    s.code()
                ));
            }
            _ => {}
        }

        // OOXML-REQ-5: "a row without a fixture is marked fixture-gap".
        if r.fixtures.is_empty() {
            let has_gap_ticket = r
                .tickets
                .iter()
                .any(|t| t.to_ascii_lowercase().contains("fixture-gap"));
            if !has_gap_ticket {
                violations.push(format!(
                    "row {:?}: no fixtures and no fixture-gap ticket (OOXML-REQ-5)",
                    r.row
                ));
            }
        }
    }

    violations
}

/// SPEC-15 "state transitions in practice" legality (U->A->M, U->M, P->M;
/// same-state is a trivial no-op; everything else -- including any move
/// out of M or out of R -- is illegal within a minor version.
pub fn is_legal_transition(before: State, after: State) -> bool {
    if before == after {
        return true;
    }
    matches!(
        (before, after),
        (State::Unsupported, State::Approximated)
            | (State::Unsupported, State::Modeled)
            | (State::Approximated, State::Modeled)
            | (State::Preserved, State::Modeled)
    )
}

/// Map a handler's leading `crate_name` segment (e.g. `xenon_model`) to
/// its crate directory name (e.g. `xenon-model`) under `crates/`.
fn crate_dir_for(crate_name: &str) -> Option<&'static str> {
    match crate_name {
        "xenon_opc" => Some("xenon-opc"),
        "xenon_xml" => Some("xenon-xml"),
        "xenon_model" => Some("xenon-model"),
        "xenon_layout" => Some("xenon-layout"),
        "xenon_raster" => Some("xenon-raster"),
        "xenon_verify" => Some("xenon-verify"),
        "xenon_anim" => Some("xenon-anim"),
        "xenon_core" => Some("xenon-core"),
        "xenon_ffi" => Some("xenon-ffi"),
        "xenon_wasm" => Some("xenon-wasm"),
        "xenon_cli" => Some("xenon-cli"),
        _ => None,
    }
}

/// Does `source` declare `ident` as a `fn`/`struct`/`enum`/`trait`/`type`/
/// `mod`? Textual heuristic (same posture as `layer_check.rs`'s TOML
/// scan): looks for one of the declaration keywords immediately followed
/// by `ident` as a whole identifier token. Does not understand visibility
/// modifiers specially (they precede the keyword, which is exactly where
/// this scan starts looking), generics, doc comments, or `impl` blocks --
/// existence-only, not a full parser.
fn declares_identifier(source: &str, ident: &str) -> bool {
    const KEYWORDS: [&str; 6] = ["fn ", "struct ", "enum ", "trait ", "type ", "mod "];
    for kw in KEYWORDS {
        let mut search_from = 0usize;
        while let Some(rel) = source[search_from..].find(kw) {
            let after = search_from + rel + kw.len();
            let rest = &source[after..];
            let ident_len = rest
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .map(char::len_utf8)
                .sum::<usize>();
            if &rest[..ident_len] == ident {
                return true;
            }
            search_from = after;
        }
    }
    false
}

fn read_crate_src_concat(workspace_root: &Path, crate_dir: &str) -> Result<String, String> {
    let src_dir = workspace_root.join("crates").join(crate_dir).join("src");
    let mut combined = String::new();
    collect_rs_files(&src_dir, &mut combined)?;
    Ok(combined)
}

fn collect_rs_files(dir: &Path, out: &mut String) -> Result<(), String> {
    let entries = fs::read_dir(dir).map_err(|e| format!("read_dir {}: {e}", dir.display()))?;
    for entry in entries {
        let entry = entry.map_err(|e| format!("dir entry under {}: {e}", dir.display()))?;
        let path = entry.path();
        if path.is_dir() {
            collect_rs_files(&path, out)?;
        } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
            let text =
                fs::read_to_string(&path).map_err(|e| format!("read {}: {e}", path.display()))?;
            out.push_str(&text);
            out.push('\n');
        }
    }
    Ok(())
}

/// For every Modeled row, verify its `handler` names a real
/// `crate::...::item` whose `item` is declared somewhere under that
/// crate's `src/` tree. Returns one violation string per row that fails.
pub fn check_handlers_exist(grid: &Grid, workspace_root: &Path) -> Vec<String> {
    let mut violations = Vec::new();
    for r in &grid.rows {
        if r.state != State::Modeled {
            continue;
        }
        let Some(handler) = &r.handler else {
            // Already reported by validate_schema; do not double-report.
            continue;
        };
        let mut segments = handler.split("::");
        let Some(crate_name) = segments.next() else {
            violations.push(format!("row {:?}: empty handler string", r.row));
            continue;
        };
        let Some(ident) = handler.rsplit("::").next() else {
            violations.push(format!(
                "row {:?}: handler {:?} has no trailing item",
                r.row, handler
            ));
            continue;
        };
        let Some(crate_dir) = crate_dir_for(crate_name) else {
            violations.push(format!(
                "row {:?}: handler {:?} names unknown crate {:?}",
                r.row, handler, crate_name
            ));
            continue;
        };
        match read_crate_src_concat(workspace_root, crate_dir) {
            Ok(source) => {
                if !declares_identifier(&source, ident) {
                    violations.push(format!(
                        "row {:?}: handler {:?} -- no `fn/struct/enum/trait/type/mod {}` found under crates/{}/src",
                        r.row, handler, ident, crate_dir
                    ));
                }
            }
            Err(e) => violations.push(format!(
                "row {:?}: handler {:?} -- could not scan crates/{}/src: {e}",
                r.row, handler, crate_dir
            )),
        }
    }
    violations
}

/// For every fixture id any row cites, verify `corpus/<id>.manifest.json`
/// exists and its own `"id"` field echoes the same string (catches both
/// missing fixtures and copy-paste id typos in one check).
pub fn check_fixtures_exist(grid: &Grid, workspace_root: &Path) -> Vec<String> {
    let mut violations = Vec::new();
    for r in &grid.rows {
        for fixture_id in &r.fixtures {
            let manifest_path = workspace_root
                .join("corpus")
                .join(format!("{fixture_id}.manifest.json"));
            match fs::read_to_string(&manifest_path) {
                Err(e) => violations.push(format!(
                    "row {:?}: fixture {:?} -- cannot read {}: {e}",
                    r.row,
                    fixture_id,
                    manifest_path.display()
                )),
                Ok(text) => match parse_json(&text) {
                    Err(e) => violations.push(format!(
                        "row {:?}: fixture {:?} -- {} is not valid JSON: {e}",
                        r.row,
                        fixture_id,
                        manifest_path.display()
                    )),
                    Ok(manifest) => {
                        let manifest_id = manifest.get("id").and_then(JsonValue::as_str);
                        if manifest_id != Some(fixture_id.as_str()) {
                            violations.push(format!(
                                "row {:?}: fixture {:?} -- manifest's own \"id\" field is {:?}, not a match",
                                r.row, fixture_id, manifest_id
                            ));
                        }
                    }
                },
            }
        }
    }
    violations
}

// ---------------------------------------------------------------------
// OOXML-REQ-4: the diagnostics-binding cross-check
// ---------------------------------------------------------------------

/// The one piece of OOXML-REQ-4 this *module* deliberately does **not**
/// implement itself, spelled out as a greppable constant so a follow-up
/// finds it by name instead of rediscovering it: the *producer* of
/// [`FixtureEmission`] records -- "open `corpus/<id>.pptx`, run it through
/// the real pipeline, collect what it emitted".
///
/// Why it is absent from *this crate* rather than merely unwritten:
/// `xenon-verify` depends on `xenon-layout` + `sha2` and nothing else (its
/// own `Cargo.toml`, whose comment records the ARCH-REQ-1 edge set on
/// purpose), so this crate cannot open an OPC package at all. A
/// corpus-running producer therefore belongs in `xenon-core`'s test tier
/// and hands its results to [`check_emitted_diagnostics`] unchanged --
/// which is exactly why the mechanism below takes emissions as data
/// rather than fetching them. **That producer now exists, for one row**:
/// `crates/xenon-core/tests/coverage_grid_diag_binding_e2e.rs` runs the
/// real `animation-timing-and-transitions` fixtures through
/// `Engine::compile_timeline` and hands this module's own
/// [`check_emitted_diagnostics`] the real result. The other three
/// claim-bearing rows still have no fixture registered
/// (`fixtures: []` in the checked-in grid, per each row's own `diag`
/// prose) and so stay `not_observed` -- this constant's own string below
/// is still accurate for them (and for any future row) precisely because
/// it names the absence *in this crate*, not in the workspace as a
/// whole; it was never correct to read it as "no such producer exists
/// anywhere", and this doc comment no longer invites that reading.
pub const OOXML_REQ_4_UNWIRED_PRODUCER: &str =
    "coverage.rs implements OOXML-REQ-4's cross-check over caller-supplied \
     FixtureEmission records; no corpus-run producer exists in this crate \
     (no OPC dependency edge), so rows with no supplied emission are \
     reported as not_observed, never as verified";

/// One corpus fixture's *observed* diagnostic emission from a real run.
///
/// The empty-vs-absent distinction is the load-bearing part of this type,
/// and it is what keeps the cross-check from inventing results:
/// - `classes` **empty** means "this fixture ran and emitted nothing" --
///   which is precisely the defect OOXML-REQ-4 names when the row claims a
///   class ("a family emitting nothing where the grid requires a
///   diagnostic is a defect").
/// - a fixture id **absent** from the slice handed to
///   [`check_emitted_diagnostics`] means something entirely different --
///   "not run, nothing known" -- and can never be a violation. It lands in
///   [`DiagnosticCrossCheck::not_observed`] instead.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FixtureEmission {
    pub fixture_id: String,
    /// Diagnostic class ids as emitted, in emission order (duplicates
    /// kept: this is a record of a run, not a set).
    pub classes: Vec<String>,
}

impl FixtureEmission {
    /// Build a record from raw class-id strings. Class ids are strings
    /// rather than [`crate::diagnostic::DiagnosticClass`] because the grid
    /// legitimately claims classes outside SPEC-06's nine-class taxonomy:
    /// the `animation-timing-and-transitions` row's own `diag` field names
    /// `invalid-value`/`invalid-structure`, which are `xenon_anim::diag`
    /// classes not yet mapped into the shared SPEC-06 envelope (that row's
    /// own note says so). Typing this as the SPEC-06 enum would silently
    /// make half of that row's own claim uncheckable -- and that row is no
    /// longer the grid's only claim-bearing one (four P/A rows claim a
    /// class as of this commit; see
    /// `exactly_four_real_p_or_a_rows_claim_a_diagnostic_class_today` in
    /// this crate's own `tests/coverage_grid_diag_binding.rs` for the
    /// authoritative, test-pinned count), though it remains the only one
    /// whose claim reaches outside the SPEC-06 enum, which is what makes
    /// the string typing load-bearing here.
    pub fn new(fixture_id: impl Into<String>, classes: &[&str]) -> FixtureEmission {
        FixtureEmission {
            fixture_id: fixture_id.into(),
            classes: classes.iter().map(|c| (*c).to_string()).collect(),
        }
    }

    /// Build a record from real SPEC-06 [`Diagnostic`] records -- the
    /// conversion the future corpus-running producer needs, kept here so
    /// that wiring is a call, not a re-design. Deliberately takes the
    /// already-built diagnostics rather than producing them (see
    /// [`OOXML_REQ_4_UNWIRED_PRODUCER`]).
    pub fn from_diagnostics(
        fixture_id: impl Into<String>,
        diagnostics: &[Diagnostic],
    ) -> FixtureEmission {
        FixtureEmission {
            fixture_id: fixture_id.into(),
            classes: diagnostics
                .iter()
                .map(|d| d.class.as_str().to_string())
                .collect(),
        }
    }
}

/// The outcome of one OOXML-REQ-4 cross-check pass. Three lists, not one,
/// because "checked and wrong", "checked and right", and "never checked"
/// are three different states and collapsing the third into either of the
/// other two is how a coverage tool starts lying.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DiagnosticCrossCheck {
    /// Real OOXML-REQ-4 defects: the fixture ran, and none of the classes
    /// its row claims came out.
    pub violations: Vec<String>,
    /// Row/fixture pairs that ran and did emit a claimed class.
    pub verified: Vec<String>,
    /// Row/fixture pairs whose row claims a class but for which no
    /// emission record was supplied at all -- an honest "unknown", the
    /// bucket a claim lands in until some caller supplies a real run's
    /// emission for it. `animation-timing-and-transitions` no longer
    /// lands here (`crates/xenon-core/tests/
    /// coverage_grid_diag_binding_e2e.rs` now supplies exactly that, and
    /// the row comes back in [`DiagnosticCrossCheck::verified`] instead);
    /// the other three claim-bearing rows still do, for the fixture-gap
    /// reason
    /// [`OOXML_REQ_4_UNWIRED_PRODUCER`]'s own doc comment now explains in
    /// full rather than the crate-wide absence this comment used to
    /// imply.
    pub not_observed: Vec<String>,
}

/// Drop every parenthesized span (nesting-aware) from `text`.
///
/// The grid's `diag` fields follow a consistent authoring convention:
/// a short machine claim, then prose commentary in parentheses and after
/// a comma/semicolon. Stripping parentheses *first* is what makes the
/// convention mechanically readable -- and it is the difference between
/// reading `"--- (no unsupported-feature diagnostic implemented yet
/// anywhere in this codebase)"` as "claims nothing" (correct: that row is
/// documenting an *absence*) and reading it as "claims unsupported-feature"
/// (a substring scan's answer, and exactly backwards).
fn strip_parenthesized(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut depth = 0usize;
    for c in text.chars() {
        match c {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    out
}

/// The diagnostic class ids a grid row's `diag` field claims, per the
/// checked-in grid's own authoring convention: parenthetical prose is
/// commentary, the claim ends at the first `,` or `;`, alternatives are
/// separated by `/`, and a leading dash run (`---`) means "no diagnostic
/// claimed". Each alternative contributes its first whitespace-delimited
/// word, which drops the severity suffix the grid sometimes appends
/// (`"duplicate-placeholder info"` -> `duplicate-placeholder`).
///
/// Returns an empty vec for every row that claims nothing -- including the
/// several rows whose commentary *mentions* a class name while stating
/// that no such diagnostic exists anywhere in the codebase yet.
pub fn claimed_diagnostic_classes(diag: &str) -> Vec<String> {
    let without_prose = strip_parenthesized(diag);
    let head_end = without_prose
        .find([',', ';'])
        .unwrap_or(without_prose.len());
    let head = without_prose[..head_end].trim();
    let mut classes: Vec<String> = Vec::new();
    for alternative in head.split('/') {
        let Some(word) = alternative.split_whitespace().next() else {
            continue;
        };
        let token = word.trim_matches(|c: char| c == '.' || c == ':');
        // The dash-run rule ("---" means *no* diagnostic claimed) lives
        // here and only here. An earlier draft also short-circuited on a
        // whole-head dash run before this loop; that guard was removed
        // once sabotage-testing showed it was fully subsumed by this one
        // -- two copies of a rule where only one can be proven load-
        // bearing is exactly the kind of unfalsifiable code this
        // project's own test discipline exists to keep out.
        if token.is_empty() || token.chars().all(|c| c == '-') {
            continue;
        }
        if !classes.iter().any(|c| c == token) {
            classes.push(token.to_string());
        }
    }
    classes
}

/// OOXML-REQ-4 (`specs/spec15.tex:42`): "Preserved-opaque and Approximated
/// families emit exactly the diagnostic class listed in their Appendix-G
/// row; the coverage scanner cross-checks emitted classes against the grid
/// on every corpus run (a family emitting nothing where the grid requires
/// a diagnostic is a defect)."
///
/// Scope, deliberately bounded, each bound for a stated reason:
/// - **P and A rows only.** The REQ names those two states; an M row's
///   `diag` (`"---"` for most of them) is not a promise this check owns,
///   and an R row's `diag` names fatal container codes (`E_ENCRYPTED`),
///   not diagnostic classes.
/// - **A multi-class claim is read as alternatives (any-of), not a
///   required set.** The grid's own animation row lists four classes that
///   arise from four different authored constructs; demanding all four
///   from every fixture would flag a fixture for exercising only one,
///   which is not a defect the REQ describes. The check therefore fires on
///   exactly the failure the REQ *does* name: nothing from the claimed set
///   came out.
/// - **Emitted classes the row does not claim are not flagged.** The REQ's
///   word is "exactly", but a [`FixtureEmission`] is per *fixture*, not
///   per *family*: one deck legitimately produces diagnostics belonging to
///   other rows entirely, and this record shape cannot attribute a class
///   back to a family. Flagging extras would therefore report noise as
///   defects. Closing that half needs family attribution on the emission
///   record -- a second follow-up, named here rather than half-done.
/// - **A claim-bearing row with zero fixtures is not reported here.** That
///   is OOXML-REQ-5's fixture-gap, which [`validate_schema`] already
///   reports; double-reporting one problem under two REQ ids makes both
///   reports harder to act on.
pub fn check_emitted_diagnostics(
    grid: &Grid,
    emissions: &[FixtureEmission],
) -> DiagnosticCrossCheck {
    let mut out = DiagnosticCrossCheck::default();
    for r in &grid.rows {
        if !matches!(r.state, State::Preserved | State::Approximated) {
            continue;
        }
        let claimed = claimed_diagnostic_classes(&r.diag);
        if claimed.is_empty() {
            // The row promises no diagnostic; there is nothing for a
            // corpus run to contradict. Silence is correct behavior here,
            // not an unchecked case.
            continue;
        }
        for fixture_id in &r.fixtures {
            let Some(emission) = emissions.iter().find(|e| &e.fixture_id == fixture_id) else {
                out.not_observed.push(format!(
                    "row {:?}: fixture {:?} -- grid claims [{}] but no emission record was supplied (not run; no verdict)",
                    r.row,
                    fixture_id,
                    claimed.join(", ")
                ));
                continue;
            };
            let matched = emission
                .classes
                .iter()
                .any(|emitted| claimed.iter().any(|want| want == emitted));
            if matched {
                out.verified.push(format!(
                    "row {:?}: fixture {:?} emitted a claimed class",
                    r.row, fixture_id
                ));
            } else {
                let emitted = if emission.classes.is_empty() {
                    "nothing at all".to_string()
                } else {
                    format!("[{}]", emission.classes.join(", "))
                };
                out.violations.push(format!(
                    "row {:?}: fixture {:?} emitted {emitted}, but the grid requires one of [{}] (OOXML-REQ-4: a family emitting nothing where the grid requires a diagnostic is a defect)",
                    r.row,
                    fixture_id,
                    claimed.join(", ")
                ));
            }
        }
    }
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::diagnostic::{DiagnosticClass, Severity};

    #[test]
    fn parses_scalars_and_containers() {
        assert_eq!(parse_json("null").unwrap(), JsonValue::Null);
        assert_eq!(parse_json("true").unwrap(), JsonValue::Bool(true));
        assert_eq!(parse_json("false").unwrap(), JsonValue::Bool(false));
        assert_eq!(parse_json("42").unwrap(), JsonValue::Num(42.0));
        assert_eq!(parse_json("-1.5e2").unwrap(), JsonValue::Num(-150.0));
        assert_eq!(
            parse_json("\"a\\nb\\\"c\"").unwrap(),
            JsonValue::Str("a\nb\"c".to_string())
        );
        assert_eq!(
            parse_json(" [1, 2, 3] ").unwrap(),
            JsonValue::Arr(vec![
                JsonValue::Num(1.0),
                JsonValue::Num(2.0),
                JsonValue::Num(3.0)
            ])
        );
    }

    #[test]
    fn object_lookup_uses_last_write_wins_overwrite_semantics() {
        // The "overwriting an already-populated value, not just filling an
        // absent one" bug class this project's standing rules call out:
        // a naive first-match lookup would silently keep the *first* "a"
        // (1.0) instead of the overwritten second one (2.0).
        let v = parse_json(r#"{"a": 1, "b": 9, "a": 2}"#).unwrap();
        assert_eq!(v.get("a"), Some(&JsonValue::Num(2.0)));
        assert_eq!(v.get("b"), Some(&JsonValue::Num(9.0)));
    }

    #[test]
    fn rejects_trailing_garbage() {
        assert!(parse_json("null garbage").is_err());
    }

    #[test]
    fn rejects_unterminated_string() {
        assert!(parse_json("\"unterminated").is_err());
    }

    #[test]
    fn parse_grid_preserves_row_order_exactly() {
        // Order/structure, not just presence: a future refactor that
        // routed rows through a keyed map (BTreeMap<String, GridRow>,
        // sorted by row id) would silently re-sort "zzz-row" before
        // "aaa-row" alphabetically; this test pins the real JSON-array
        // order instead.
        let json = r#"{
            "coverage_version": "0.1.0",
            "rows": [
                {"row":"zzz-row","family":"f","state":"P","since":"0.1.0","owner":"01","phase":"now","diag":"---","fixtures":[],"attr_mask":null,"delta":null,"ppt_notes":[],"tickets":["fixture-gap"],"handler":null},
                {"row":"aaa-row","family":"f","state":"P","since":"0.1.0","owner":"01","phase":"now","diag":"---","fixtures":[],"attr_mask":null,"delta":null,"ppt_notes":[],"tickets":["fixture-gap"],"handler":null},
                {"row":"mmm-row","family":"f","state":"P","since":"0.1.0","owner":"01","phase":"now","diag":"---","fixtures":[],"attr_mask":null,"delta":null,"ppt_notes":[],"tickets":["fixture-gap"],"handler":null}
            ]
        }"#;
        let grid = parse_grid(json).unwrap();
        let ids: Vec<&str> = grid.rows.iter().map(|r| r.row.as_str()).collect();
        assert_eq!(ids, vec!["zzz-row", "aaa-row", "mmm-row"]);
    }

    fn sample_row(
        row: &str,
        state: &str,
        delta: Option<&str>,
        fixtures: &[&str],
        handler: Option<&str>,
        tickets: &[&str],
    ) -> String {
        format!(
            r#"{{"row":{row:?},"family":"f","state":{state:?},"since":"0.1.0","owner":"01","phase":"now","diag":"---","fixtures":{fixtures:?},"attr_mask":null,"delta":{delta},"ppt_notes":[],"tickets":{tickets:?},"handler":{handler}}}"#,
            delta = delta
                .map(|d| format!("{d:?}"))
                .unwrap_or_else(|| "null".to_string()),
            handler = handler
                .map(|h| format!("{h:?}"))
                .unwrap_or_else(|| "null".to_string()),
        )
    }

    #[test]
    fn validate_schema_accepts_a_well_formed_grid() {
        let json = format!(
            r#"{{"coverage_version":"0.1.0","rows":[{},{},{}]}}"#,
            sample_row(
                "m-row",
                "M",
                None,
                &["00_smoke/minimal"],
                Some("xenon_model::lift::lift_presentation"),
                &[]
            ),
            sample_row(
                "a-row",
                "A",
                Some("nearest preset"),
                &["00_smoke/minimal"],
                None,
                &[]
            ),
            sample_row("p-row", "P", None, &[], None, &["fixture-gap: none yet"]),
        );
        let grid = parse_grid(&json).unwrap();
        assert_eq!(validate_schema(&grid), Vec::<String>::new());
    }

    #[test]
    fn validate_schema_rejects_modeled_row_without_fixtures() {
        let json = format!(
            r#"{{"coverage_version":"0.1.0","rows":[{}]}}"#,
            sample_row(
                "m-row",
                "M",
                None,
                &[],
                Some("xenon_model::lift::lift_presentation"),
                &["fixture-gap"]
            ),
        );
        let grid = parse_grid(&json).unwrap();
        let violations = validate_schema(&grid);
        assert!(
            violations
                .iter()
                .any(|v| v.contains("requires >=1 fixture")),
            "violations: {violations:?}"
        );
    }

    #[test]
    fn validate_schema_rejects_modeled_row_without_handler() {
        let json = format!(
            r#"{{"coverage_version":"0.1.0","rows":[{}]}}"#,
            sample_row("m-row", "M", None, &["00_smoke/minimal"], None, &[]),
        );
        let grid = parse_grid(&json).unwrap();
        let violations = validate_schema(&grid);
        assert!(
            violations
                .iter()
                .any(|v| v.contains("requires a non-null handler")),
            "violations: {violations:?}"
        );
    }

    #[test]
    fn validate_schema_rejects_approximated_row_without_delta() {
        let json = format!(
            r#"{{"coverage_version":"0.1.0","rows":[{}]}}"#,
            sample_row("a-row", "A", None, &["00_smoke/minimal"], None, &[]),
        );
        let grid = parse_grid(&json).unwrap();
        let violations = validate_schema(&grid);
        assert!(
            violations
                .iter()
                .any(|v| v.contains("requires a non-null delta")),
            "violations: {violations:?}"
        );
    }

    #[test]
    fn validate_schema_rejects_non_approximated_row_with_delta() {
        let json = format!(
            r#"{{"coverage_version":"0.1.0","rows":[{}]}}"#,
            sample_row(
                "p-row",
                "P",
                Some("should not be here"),
                &[],
                None,
                &["fixture-gap"]
            ),
        );
        let grid = parse_grid(&json).unwrap();
        let violations = validate_schema(&grid);
        assert!(
            violations.iter().any(|v| v.contains("delta must be null")),
            "violations: {violations:?}"
        );
    }

    #[test]
    fn validate_schema_rejects_missing_fixture_gap_ticket() {
        let json = format!(
            r#"{{"coverage_version":"0.1.0","rows":[{}]}}"#,
            sample_row("p-row", "P", None, &[], None, &["unrelated ticket"]),
        );
        let grid = parse_grid(&json).unwrap();
        let violations = validate_schema(&grid);
        assert!(
            violations.iter().any(|v| v.contains("fixture-gap")),
            "violations: {violations:?}"
        );
    }

    #[test]
    fn validate_schema_rejects_duplicate_row_ids() {
        let json = format!(
            r#"{{"coverage_version":"0.1.0","rows":[{},{}]}}"#,
            sample_row("dup", "P", None, &[], None, &["fixture-gap"]),
            sample_row("dup", "P", None, &[], None, &["fixture-gap"]),
        );
        let grid = parse_grid(&json).unwrap();
        let violations = validate_schema(&grid);
        assert!(violations.iter().any(|v| v.contains("duplicate row id")));
    }

    #[test]
    fn transition_legality_matches_spec15_grid_semantics() {
        assert!(is_legal_transition(State::Unsupported, State::Approximated));
        assert!(is_legal_transition(State::Unsupported, State::Modeled));
        assert!(is_legal_transition(State::Approximated, State::Modeled));
        assert!(is_legal_transition(State::Preserved, State::Modeled));
        assert!(is_legal_transition(State::Modeled, State::Modeled));

        // M -> anything else is forbidden within a minor version.
        assert!(!is_legal_transition(State::Modeled, State::Approximated));
        assert!(!is_legal_transition(State::Modeled, State::Unsupported));
        assert!(!is_legal_transition(State::Modeled, State::Preserved));
        // R is terminal by policy.
        assert!(!is_legal_transition(State::Rejected, State::Unsupported));
        assert!(!is_legal_transition(State::Rejected, State::Modeled));
        // Not a stated legal step (only U->A, U->M, A->M, P->M are named).
        assert!(!is_legal_transition(State::Preserved, State::Approximated));
        assert!(!is_legal_transition(
            State::Approximated,
            State::Unsupported
        ));
    }

    #[test]
    fn declares_identifier_finds_fn_and_struct_but_not_substrings() {
        let src = "pub struct Foo { }\nfn bar(x: i32) -> i32 { x }\nfn barometer() {}\n";
        assert!(declares_identifier(src, "Foo"));
        assert!(declares_identifier(src, "bar"));
        // Must not false-positive on an identifier that is merely a
        // substring/prefix of a real declaration.
        assert!(!declares_identifier(src, "ba"));
        assert!(!declares_identifier(src, "Nonexistent"));
    }

    // -----------------------------------------------------------------
    // OOXML-REQ-4 diagnostics binding (check 4)
    // -----------------------------------------------------------------

    fn diag_row(row: &str, state: &str, diag: &str, fixtures: &[&str]) -> String {
        format!(
            r#"{{"row":{row:?},"family":"f","state":{state:?},"since":"0.1.0","owner":"01","phase":"now","diag":{diag:?},"fixtures":{fixtures:?},"attr_mask":null,"delta":{delta},"ppt_notes":[],"tickets":[],"handler":{handler}}}"#,
            delta = if state == "A" {
                "\"rendered as nearest preset\""
            } else {
                "null"
            },
            handler = if state == "M" {
                "\"xenon_model::lift::lift_presentation\""
            } else {
                "null"
            },
        )
    }

    fn grid_of(rows: &[String]) -> Grid {
        let json = format!(
            r#"{{"coverage_version":"0.1.0","rows":[{}]}}"#,
            rows.join(",")
        );
        parse_grid(&json).unwrap()
    }

    #[test]
    fn claimed_classes_reads_slash_separated_alternatives_before_the_prose() {
        // Verbatim from tools/coverage-grid.json's own
        // animation-timing-and-transitions row -- the only P/A row whose
        // claim is a multi-class slash-separated alternation, which is
        // what this test exercises. (It is no longer the only
        // claim-bearing row at all: four P/A rows claim a class as of this
        // commit, pinned by
        // `exactly_four_real_p_or_a_rows_claim_a_diagnostic_class_today`
        // in tests/coverage_grid_diag_binding.rs. The other three each
        // claim a single class, so they exercise no alternation.)
        let diag = "unsupported-feature / broken-reference / invalid-value / invalid-structure, \
                    surfaced in the diagnostics[] array of the IR document \
                    Engine::compile_timeline returns (xenon_anim::diag::Diagnostic -> \
                    xenon_core::timeline::push_diagnostic). Not yet mapped into the shared \
                    SPEC-06 Diagnostic envelope";
        assert_eq!(
            claimed_diagnostic_classes(diag),
            vec![
                "unsupported-feature".to_string(),
                "broken-reference".to_string(),
                "invalid-value".to_string(),
                "invalid-structure".to_string(),
            ]
        );
    }

    #[test]
    fn claimed_classes_ignores_a_class_named_only_inside_absence_prose() {
        // The trap a substring scan walks straight into: four rows of the
        // real grid write "---" and then explain, in parentheses, that no
        // such diagnostic exists. Reading those as *claims* would invert
        // the row's meaning and make check 4 demand emissions the grid
        // explicitly says nothing produces.
        assert!(claimed_diagnostic_classes(
            "--- (no unsupported-feature diagnostic implemented yet anywhere in this codebase)"
        )
        .is_empty());
        assert!(claimed_diagnostic_classes(
            "--- (silent by design at this layer; no dedicated diagnostic exists for this class yet)"
        )
        .is_empty());
        assert!(claimed_diagnostic_classes("---").is_empty());
        // Severity words after the class id are commentary, not a class.
        assert_eq!(
            claimed_diagnostic_classes(
                "duplicate-placeholder info (xenon_model::diag::Diagnostic::DuplicatePlaceholder) \
                 on idx collision only; no separate orphan diagnostic exists yet"
            ),
            vec!["duplicate-placeholder".to_string()]
        );
    }

    #[test]
    fn claimed_classes_do_not_leak_slash_separated_words_out_of_parenthetical_prose() {
        // Why parentheses are stripped *before* the head is split on '/':
        // the grid writes explanatory parentheticals that themselves
        // contain slashes, and splitting first turns each fragment into a
        // bogus "claimed class". Verbatim from the real grid's
        // package-open-rejection-cfb-and-non-opc row -- without the strip
        // this parses as four claims (E_ENCRYPTED, E_NOT_OPC, truncated,
        // oversized-scan), two of them prose words.
        assert_eq!(
            claimed_diagnostic_classes(
                "E_ENCRYPTED (CFB signature) / E_NOT_OPC (no EOCD / truncated / oversized-scan)"
            ),
            vec!["E_ENCRYPTED".to_string(), "E_NOT_OPC".to_string()]
        );

        // The same hazard on a P-row-shaped claim, where the consequence
        // is worse than noise: a leaked fragment ("audio") would silently
        // *satisfy* the row for any fixture that emitted a class of that
        // name, so a real OOXML-REQ-4 defect could pass unnoticed.
        assert_eq!(
            claimed_diagnostic_classes("unsupported-feature (media/audio and media/video posters)"),
            vec!["unsupported-feature".to_string()]
        );
    }

    #[test]
    fn cross_check_verifies_a_row_whose_claimed_class_was_emitted() {
        let grid = grid_of(&[diag_row(
            "p-claims",
            "P",
            "unsupported-feature / broken-reference, prose after the comma",
            &["00_smoke/synthetic"],
        )]);
        let emissions = [FixtureEmission::new(
            "00_smoke/synthetic",
            &["broken-reference"],
        )];
        let result = check_emitted_diagnostics(&grid, &emissions);
        assert_eq!(result.violations, Vec::<String>::new());
        assert_eq!(result.not_observed, Vec::<String>::new());
        assert_eq!(result.verified.len(), 1, "verified: {:?}", result.verified);
    }

    #[test]
    fn cross_check_reports_a_row_whose_claimed_class_is_absent_as_a_defect() {
        // OOXML-REQ-4's own named defect, in both its shapes: the fixture
        // ran and emitted nothing, and the fixture ran and emitted only
        // classes the row does not claim.
        let grid = grid_of(&[
            diag_row("p-silent", "P", "unsupported-feature", &["00_smoke/silent"]),
            diag_row(
                "a-wrong-class",
                "A",
                "unsupported-feature",
                &["00_smoke/wrong"],
            ),
        ]);
        let emissions = [
            FixtureEmission::new("00_smoke/silent", &[]),
            FixtureEmission::new("00_smoke/wrong", &["off-slide", "contrast"]),
        ];
        let result = check_emitted_diagnostics(&grid, &emissions);
        assert_eq!(
            result.verified,
            Vec::<String>::new(),
            "neither row emitted a claimed class"
        );
        assert_eq!(
            result.violations.len(),
            2,
            "violations: {:?}",
            result.violations
        );
        assert!(
            result.violations[0].contains("\"p-silent\"")
                && result.violations[0].contains("nothing at all"),
            "violations: {:?}",
            result.violations
        );
        assert!(
            result.violations[1].contains("\"a-wrong-class\"")
                && result.violations[1].contains("[off-slide, contrast]"),
            "violations: {:?}",
            result.violations
        );
        assert!(
            result.violations.iter().all(|v| v.contains("OOXML-REQ-4")),
            "every violation must cite the REQ it enforces: {:?}",
            result.violations
        );
    }

    #[test]
    fn cross_check_leaves_a_row_claiming_no_diagnostic_completely_alone() {
        // A P row that promises nothing cannot be contradicted by a run
        // that produced nothing -- and must not be quietly counted as
        // "verified" either, which would inflate the check's own coverage.
        let grid = grid_of(&[diag_row(
            "p-no-claim",
            "P",
            "--- (silent by design at this layer; no dedicated diagnostic exists for this class yet)",
            &["00_smoke/quiet"],
        )]);
        let emissions = [FixtureEmission::new("00_smoke/quiet", &[])];
        let result = check_emitted_diagnostics(&grid, &emissions);
        assert_eq!(result, DiagnosticCrossCheck::default());

        // Same row, same silence, but now the fixture was never run: still
        // nothing to say.
        let result_unrun = check_emitted_diagnostics(&grid, &[]);
        assert_eq!(result_unrun, DiagnosticCrossCheck::default());
    }

    #[test]
    fn cross_check_reports_an_unsupplied_fixture_as_not_observed_never_verified() {
        // The property that makes the un-wired producer honest rather than
        // a silent green tick: with no emission records at all, a claim
        // is "unknown", not "passing" and not "failing".
        let grid = grid_of(&[diag_row(
            "p-claims",
            "P",
            "unsupported-feature",
            &["00_smoke/never-run"],
        )]);
        let result = check_emitted_diagnostics(&grid, &[]);
        assert_eq!(result.violations, Vec::<String>::new());
        assert_eq!(result.verified, Vec::<String>::new());
        assert_eq!(
            result.not_observed.len(),
            1,
            "not_observed: {:?}",
            result.not_observed
        );
        assert!(
            result.not_observed[0].contains("no emission record was supplied"),
            "not_observed: {:?}",
            result.not_observed
        );
    }

    #[test]
    fn cross_check_covers_p_and_a_rows_only_not_m_or_r() {
        // OOXML-REQ-4 binds Preserved-opaque and Approximated families.
        // An M row's diag is not this check's promise, and an R row's diag
        // names container fatal codes (E_ENCRYPTED), not diagnostic
        // classes -- neither may be turned into a defect by a run that
        // emitted nothing.
        let grid = grid_of(&[
            diag_row("m-row", "M", "duplicate-placeholder info", &["00_smoke/m"]),
            diag_row(
                "r-row",
                "R",
                "E_ENCRYPTED (CFB signature) / E_NOT_OPC (no EOCD)",
                &["00_smoke/r"],
            ),
        ]);
        let emissions = [
            FixtureEmission::new("00_smoke/m", &[]),
            FixtureEmission::new("00_smoke/r", &[]),
        ];
        assert_eq!(
            check_emitted_diagnostics(&grid, &emissions),
            DiagnosticCrossCheck::default()
        );
    }

    #[test]
    fn fixture_emission_from_real_spec06_diagnostics_uses_the_wire_class_ids() {
        // The plumbing the future corpus-run producer calls: real
        // Diagnostic records in, the grid's own class-id spelling out.
        let object_id = crate::diagnostic::ObjectId::from_key("shape#1");
        let diagnostics = [
            Diagnostic::new(
                DiagnosticClass::OffSlide,
                Severity::Error,
                1,
                object_id,
                None,
                "off slide",
            ),
            Diagnostic::new(
                DiagnosticClass::UnsupportedFeature,
                Severity::Info,
                1,
                object_id,
                None,
                "preserved opaquely",
            ),
        ];
        let emission = FixtureEmission::from_diagnostics("00_smoke/minimal", &diagnostics);
        assert_eq!(emission.fixture_id, "00_smoke/minimal");
        assert_eq!(
            emission.classes,
            vec!["off-slide".to_string(), "unsupported-feature".to_string()]
        );

        // And those ids really are what the cross-check matches on: a row
        // claiming unsupported-feature is satisfied by this emission.
        let grid = grid_of(&[diag_row(
            "p-claims",
            "P",
            "unsupported-feature",
            &["00_smoke/minimal"],
        )]);
        let result = check_emitted_diagnostics(&grid, &[emission]);
        assert_eq!(result.violations, Vec::<String>::new());
        assert_eq!(result.verified.len(), 1);
    }
}
