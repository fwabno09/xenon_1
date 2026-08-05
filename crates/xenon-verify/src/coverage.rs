//! SPEC-15 OOXML Feature Coverage Matrix: the machine grid's reader +
//! self-consistency checks (OOXML-REQ-1..5, "Grid machine format" /
//! "Grid semantics (expanded)").
//!
//! This module is the tiny opening corner of the "coverage scanner
//! (infrastructure)" section describes, not that scanner in full (there is
//! no build-time dispatch-table inventory pass here, and no CI wiring) --
//! it gives the checked-in grid (`tools/coverage-grid.json`) a real parser
//! and the three checks the spec text states as load-bearing:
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
//!
//! No third-party JSON crate is used (an addition would need its own
//! dependency-intake doc first, ARCH-REQ-18); [`JsonValue`] is a small
//! hand-rolled parser scoped to exactly what this grid's schema needs,
//! same posture as `layer_check.rs`'s hand-rolled TOML dependency scan.

use std::fs;
use std::path::Path;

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
            JsonValue::Obj(fields) => fields
                .iter()
                .rev()
                .find(|(k, _)| k == key)
                .map(|(_, v)| v),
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
                Some(c) => return Err(format!("expected ',' or ']' in array, found '{}'", c as char)),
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
        let state = State::parse(&state_code)
            .ok_or_else(|| format!("row {row:?}: invalid state code {state_code:?} (want one of M/P/A/U/R)"))?;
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
                violations.push(format!("row {:?}: state A requires a non-null delta", r.row));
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
            violations.push(format!("row {:?}: handler {:?} has no trailing item", r.row, handler));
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

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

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

    fn sample_row(row: &str, state: &str, delta: Option<&str>, fixtures: &[&str], handler: Option<&str>, tickets: &[&str]) -> String {
        format!(
            r#"{{"row":{row:?},"family":"f","state":{state:?},"since":"0.1.0","owner":"01","phase":"now","diag":"---","fixtures":{fixtures:?},"attr_mask":null,"delta":{delta},"ppt_notes":[],"tickets":{tickets:?},"handler":{handler}}}"#,
            delta = delta.map(|d| format!("{d:?}")).unwrap_or_else(|| "null".to_string()),
            handler = handler.map(|h| format!("{h:?}")).unwrap_or_else(|| "null".to_string()),
        )
    }

    #[test]
    fn validate_schema_accepts_a_well_formed_grid() {
        let json = format!(
            r#"{{"coverage_version":"0.1.0","rows":[{},{},{}]}}"#,
            sample_row("m-row", "M", None, &["00_smoke/minimal"], Some("xenon_model::lift::lift_presentation"), &[]),
            sample_row("a-row", "A", Some("nearest preset"), &["00_smoke/minimal"], None, &[]),
            sample_row("p-row", "P", None, &[], None, &["fixture-gap: none yet"]),
        );
        let grid = parse_grid(&json).unwrap();
        assert_eq!(validate_schema(&grid), Vec::<String>::new());
    }

    #[test]
    fn validate_schema_rejects_modeled_row_without_fixtures() {
        let json = format!(
            r#"{{"coverage_version":"0.1.0","rows":[{}]}}"#,
            sample_row("m-row", "M", None, &[], Some("xenon_model::lift::lift_presentation"), &["fixture-gap"]),
        );
        let grid = parse_grid(&json).unwrap();
        let violations = validate_schema(&grid);
        assert!(
            violations.iter().any(|v| v.contains("requires >=1 fixture")),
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
            violations.iter().any(|v| v.contains("requires a non-null handler")),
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
            violations.iter().any(|v| v.contains("requires a non-null delta")),
            "violations: {violations:?}"
        );
    }

    #[test]
    fn validate_schema_rejects_non_approximated_row_with_delta() {
        let json = format!(
            r#"{{"coverage_version":"0.1.0","rows":[{}]}}"#,
            sample_row("p-row", "P", Some("should not be here"), &[], None, &["fixture-gap"]),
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
        assert!(!is_legal_transition(State::Approximated, State::Unsupported));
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
}
