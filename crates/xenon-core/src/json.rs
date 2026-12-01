//! Crate-local JSON *scanning* primitives, shared by every `xenon-core`
//! module that has to read a caller-supplied JSON string across an API
//! boundary ([`crate::model_view`]'s `query_json`, [`crate::open_options`]'s
//! `opts_json`).
//!
//! **Why hand-rolled, still.** No JSON crate exists anywhere in this
//! workspace: `serde`/`serde_json` are both still `pending` in
//! `docs/PROGRESS.md`'s "Network use to date" note, and admitting one is a
//! scored dependency-intake change request under `docs/dependency-intake.md`
//! (`Cargo.toml`'s `[workspace.dependencies]` header spells out the same
//! rule), not something a feature slice gets to do on the side. So the
//! parsing stays hand-rolled — but in *one* place. This module is the
//! extraction of the recursive-descent scanner [`crate::model_view`] wrote
//! first and privately, moved here verbatim (plus [`parse_unsigned_integer`],
//! which is new this run) the moment a second caller needed it, following
//! exactly the precedent [`crate::error::json_escape_into`] set on the
//! *writing* side: "same crate, same JSON posture, one escaper".
//!
//! **Deliberately not a general-purpose JSON library.** Nothing here
//! materializes a JSON value type: [`skip_value`] walks arbitrarily nested
//! objects/arrays/strings/numbers/literals *correctly* — which is what makes
//! API-REQ-28's "unknown JSON option fields are ignored (forward
//! compatibility)" implementable at all — but it only ever returns the index
//! just past the value it skipped. The two things a caller can actually get
//! *out* of this module are a string ([`parse_string`]) and a non-negative
//! integer ([`parse_unsigned_integer`]), because those are the only two value
//! shapes any `xenon-core` API argument reads today. When a query kind or an
//! option group needs something richer (arrays of blob names for the FontSet
//! directives App. L C.2 names, say), the honest move is to grow this module
//! deliberately or to run the intake for a real library — not to bolt a
//! second private scanner onto whichever module needed it.
//!
//! Positions are `char` indices into a `&[char]`, never byte offsets: the
//! callers convert once with `.chars().collect()` and every function here
//! indexes with `.get()`, so a multi-byte input can never panic on a slice
//! boundary and a truncated input can never index out of bounds.

/// Skip ASCII JSON whitespace (space, tab, CR, LF — the exact four bytes
/// the JSON grammar, RFC 8259 §2, names as insignificant whitespace).
pub(crate) fn skip_ws(chars: &[char], mut i: usize) -> usize {
    while matches!(chars.get(i), Some(' ' | '\t' | '\r' | '\n')) {
        i += 1;
    }
    i
}

/// Parse a JSON string starting at `chars[i] == '"'`. Returns the
/// unescaped value and the index just past the closing quote. Handles the
/// full RFC 8259 escape set (`\" \\ \/ \b \f \n \r \t \uXXXX`) — deliberately
/// *not* surrogate-pair aware for `\uD800`-`\uDFFF` (a lone/paired
/// surrogate escape is rejected via [`char::from_u32`] returning `None`):
/// none of the API arguments this module serves — `model_view`'s six query
/// kinds (App. L C.2), `open`'s option field names — has any documented need
/// for astral-plane characters, and a half-implemented surrogate-pair joiner
/// would be more attack surface than the cases it would fix.
pub(crate) fn parse_string(chars: &[char], i: usize) -> Result<(String, usize), String> {
    if chars.get(i) != Some(&'"') {
        return Err(format!("expected '\"' to start a string at position {i}"));
    }
    let mut j = i + 1;
    let mut out = String::new();
    loop {
        match chars.get(j) {
            None => return Err("unterminated JSON string".to_string()),
            Some('"') => return Ok((out, j + 1)),
            Some('\\') => {
                let esc = *chars
                    .get(j + 1)
                    .ok_or_else(|| "unterminated escape sequence".to_string())?;
                match esc {
                    '"' => {
                        out.push('"');
                        j += 2;
                    }
                    '\\' => {
                        out.push('\\');
                        j += 2;
                    }
                    '/' => {
                        out.push('/');
                        j += 2;
                    }
                    'n' => {
                        out.push('\n');
                        j += 2;
                    }
                    't' => {
                        out.push('\t');
                        j += 2;
                    }
                    'r' => {
                        out.push('\r');
                        j += 2;
                    }
                    'b' => {
                        out.push('\u{8}');
                        j += 2;
                    }
                    'f' => {
                        out.push('\u{c}');
                        j += 2;
                    }
                    'u' => {
                        let hex: String = chars.get(j + 2..j + 6).map_or_else(
                            || Err("truncated \\u escape".to_string()),
                            |cs| Ok(cs.iter().collect()),
                        )?;
                        let cp = u32::from_str_radix(&hex, 16)
                            .map_err(|_| format!("invalid \\u escape hex digits {hex:?}"))?;
                        let ch = char::from_u32(cp)
                            .ok_or_else(|| format!("invalid \\u escape codepoint {cp:#06x}"))?;
                        out.push(ch);
                        j += 6;
                    }
                    other => return Err(format!("unsupported escape sequence \\{other}")),
                }
            }
            Some(&c) => {
                out.push(c);
                j += 1;
            }
        }
    }
}

/// Skip a `true`/`false`/`null` literal, requiring an exact match.
pub(crate) fn skip_literal(chars: &[char], i: usize, lit: &str) -> Result<usize, String> {
    let lit_len = lit.chars().count();
    if chars
        .get(i..i + lit_len)
        .is_some_and(|s| s.iter().copied().eq(lit.chars()))
    {
        Ok(i + lit_len)
    } else {
        Err(format!("expected literal {lit:?}"))
    }
}

/// Skip a JSON number (RFC 8259 §6 grammar, structurally — the digits are
/// never parsed into a Rust numeric type since [`skip_value`]'s callers only
/// need to get *past* the value correctly). [`parse_unsigned_integer`] is the
/// function to reach for when the number's value is actually wanted.
///
/// `pub(crate)`: [`crate::render_opts`] needs this exact scanning
/// primitive to skip past `render_png`'s own `opts_json` numeric fields,
/// the same "one shared scanner, not a second hand-rolled copy" posture
/// this module's own doc comment already establishes for its siblings.
pub(crate) fn skip_number(chars: &[char], mut i: usize) -> Result<usize, String> {
    if chars.get(i) == Some(&'-') {
        i += 1;
    }
    let int_start = i;
    while chars.get(i).is_some_and(char::is_ascii_digit) {
        i += 1;
    }
    if i == int_start {
        return Err("invalid number: no integer digits".to_string());
    }
    if chars.get(i) == Some(&'.') {
        i += 1;
        let frac_start = i;
        while chars.get(i).is_some_and(char::is_ascii_digit) {
            i += 1;
        }
        if i == frac_start {
            return Err("invalid number: no digits after decimal point".to_string());
        }
    }
    if matches!(chars.get(i), Some('e' | 'E')) {
        i += 1;
        if matches!(chars.get(i), Some('+' | '-')) {
            i += 1;
        }
        let exp_start = i;
        while chars.get(i).is_some_and(char::is_ascii_digit) {
            i += 1;
        }
        if i == exp_start {
            return Err("invalid number: no digits in exponent".to_string());
        }
    }
    Ok(i)
}

/// Parse a JSON number that must be a **non-negative integer**, returning its
/// `u64` value and the index just past its last digit.
///
/// Stricter than [`skip_number`] on purpose, and the strictness is the point:
/// every value this function is asked for is an engine *ceiling*
/// (API-REQ-19's "limits ... fixed at `open`"), i.e. a count of parts, bytes,
/// nodes, or nesting levels. A negative ceiling is meaningless; `1.5` and
/// `1e6` are perfectly legal JSON numbers whose conversion to a count would
/// need rounding/overflow rules no spec text in this project defines, so
/// rather than invent them this function refuses the input and lets the
/// caller report a typed error naming the offending option. Leading zeros are
/// rejected because RFC 8259 §6's own grammar (`int = zero / (digit1-9
/// *DIGIT)`) forbids them — accepting `007` here would make this parser
/// quietly more permissive than the encoders on the other side of the
/// boundary.
///
/// The `u64` ceiling is the widest any limit field in
/// `xenon_opc::container::OpcLimits`/`xenon_xml::guard::XmlLimits` uses;
/// narrowing to `u32`/`usize` (and reporting *that* overflow with the option's
/// own name) is the caller's job, not this function's.
pub(crate) fn parse_unsigned_integer(chars: &[char], i: usize) -> Result<(u64, usize), String> {
    if chars.get(i) == Some(&'-') {
        return Err("must be a non-negative integer, but is negative".to_string());
    }
    let mut j = i;
    let mut digits = String::new();
    while let Some(&c) = chars.get(j) {
        if !c.is_ascii_digit() {
            break;
        }
        digits.push(c);
        j += 1;
    }
    if digits.is_empty() {
        return Err("must be a JSON number".to_string());
    }
    if digits.len() > 1 && digits.starts_with('0') {
        return Err(format!(
            "must not carry a leading zero (RFC 8259 §6 forbids it), got {digits:?}"
        ));
    }
    if matches!(chars.get(j), Some('.' | 'e' | 'E')) {
        return Err("must be an integer, not a fraction or an exponent".to_string());
    }
    let value = digits
        .parse::<u64>()
        .map_err(|_| format!("{digits} is outside the u64 range every engine ceiling uses"))?;
    Ok((value, j))
}

/// Skip one JSON value of any kind (string/number/`true`/`false`/`null`/
/// object/array), recursively. This is what lets a caller tolerate arbitrary
/// fields it does not itself understand (API-REQ-28's forward-compatibility
/// rule) without needing a full value model — the value's *characters* are
/// skipped, never built into a Rust value.
pub(crate) fn skip_value(chars: &[char], i: usize) -> Result<usize, String> {
    let i = skip_ws(chars, i);
    match chars.get(i) {
        Some('"') => parse_string(chars, i).map(|(_, next)| next),
        Some('{') => skip_container(chars, i, '{', '}'),
        Some('[') => skip_container(chars, i, '[', ']'),
        Some('t') => skip_literal(chars, i, "true"),
        Some('f') => skip_literal(chars, i, "false"),
        Some('n') => skip_literal(chars, i, "null"),
        Some(c) if *c == '-' || c.is_ascii_digit() => skip_number(chars, i),
        Some(other) => Err(format!(
            "unexpected character {other:?} starting a JSON value"
        )),
        None => Err("unexpected end of input while skipping a JSON value".to_string()),
    }
}

/// Split one JSON **array** into the raw source text of each element, in
/// document order. `json` must be exactly one array, optionally surrounded
/// by insignificant whitespace, and nothing else.
///
/// **Why this joined the module** (the growth this module's own doc comment
/// says to do "deliberately"): [`crate::transaction`]'s `apply_transaction`
/// envelope is `{"ops":[Op, ...]}` (DM-REQ-17), and an *array of objects* is
/// the first API argument shape in this crate whose elements a caller
/// actually has to get at — every previous caller
/// ([`crate::model_view`]'s `kind`, [`crate::open_options`]'s ceilings,
/// [`crate::render_opts`]'s `scale`) reads scalar fields out of one flat
/// object and skips everything else. The alternative was a second private
/// array walker in `transaction.rs`, which is exactly the duplicate this
/// module exists to prevent.
///
/// Elements come back as their own **source text** (`{"reset_all":{}}`,
/// `"a string"`, `5`), not as any materialized value — the same posture
/// [`crate::model_view::extract_top_level_raw`] already takes for object
/// field values, so a caller types each element itself (here, by handing it
/// straight back to [`object_fields`]). The re-`chars()`-collect that costs
/// at each nesting level is deliberate and bounded: these are
/// caller-supplied API envelopes measured in kilobytes, not documents.
pub(crate) fn array_elements(json: &str) -> Result<Vec<String>, String> {
    let chars: Vec<char> = json.chars().collect();
    let start = skip_ws(&chars, 0);
    if chars.get(start) != Some(&'[') {
        return Err("expected a top-level JSON array".to_string());
    }
    let (items, next) = scan_container_items(&chars, start, '[', ']')?;
    if skip_ws(&chars, next) != chars.len() {
        return Err("trailing content after the top-level array".to_string());
    }
    Ok(items.into_iter().map(|(_, value)| value).collect())
}

/// Split one JSON **object** into its `(key, raw value source)` pairs, in
/// document order, **duplicates included and in order** — resolving a
/// repeated key is the caller's job, and every caller in this crate applies
/// the same last-wins rule
/// [`crate::model_view::extract_top_level_raw`]'s own doc comment already
/// fixed for the single-key case. `json` must be exactly one object,
/// optionally surrounded by insignificant whitespace, and nothing else.
///
/// The general form of the walk `extract_top_level_raw` does for one key.
/// That function is deliberately **not** re-expressed on top of this one in
/// this slice: it is on the hot path of three shipped option/query parsers
/// whose error strings and last-wins behavior are pinned by their own
/// tests, and swapping their scanner out is a refactor with no behavior
/// gain rather than part of the transaction grammar. What this slice does
/// guarantee is that no *second* scanner was written — both live here, over
/// the same [`parse_string`]/[`skip_value`] primitives, so the
/// string-escape and nesting traps are fixed in one place.
pub(crate) fn object_fields(json: &str) -> Result<Vec<(String, String)>, String> {
    let chars: Vec<char> = json.chars().collect();
    let start = skip_ws(&chars, 0);
    if chars.get(start) != Some(&'{') {
        return Err("expected a top-level JSON object".to_string());
    }
    let (items, next) = scan_container_items(&chars, start, '{', '}')?;
    if skip_ws(&chars, next) != chars.len() {
        return Err("trailing content after the top-level object".to_string());
    }
    // `key` is `Some` for every item of a `'{'` container by construction
    // (see [`scan_container_items`]); `unwrap_or_default` states that
    // without reaching for `unwrap`, which this crate's lint config denies.
    Ok(items
        .into_iter()
        .map(|(key, value)| (key.unwrap_or_default(), value))
        .collect())
}

/// One container's items as [`scan_container_items`] returns them: the
/// key (`Some` only for `'{'` containers) and the item's raw value source.
type ContainerItems = Vec<(Option<String>, String)>;

/// The shared item walk behind [`array_elements`] and [`object_fields`]:
/// one pass over a `{...}`/`[...]` container starting at `chars[i] == open`,
/// returning each item's `(key, raw value source)` and the index just past
/// the closing delimiter. Keys are `Some` exactly when `open == '{'`.
///
/// Deliberately shaped like [`skip_container`]'s own loop (same `open ==
/// '{'` branch, same `,`/close dispatch) because it is that loop with the
/// values *kept* instead of discarded — the two must agree about what a
/// well-formed container is, and the cheapest way to guarantee that is for
/// them to read as the same code.
fn scan_container_items(
    chars: &[char],
    i: usize,
    open: char,
    close: char,
) -> Result<(ContainerItems, usize), String> {
    debug_assert_eq!(chars.get(i), Some(&open));
    let mut items: ContainerItems = Vec::new();
    let mut j = skip_ws(chars, i + 1);
    if chars.get(j) == Some(&close) {
        return Ok((items, j + 1));
    }
    loop {
        let key = if open == '{' {
            j = skip_ws(chars, j);
            let (key, next) = parse_string(chars, j)?;
            j = skip_ws(chars, next);
            if chars.get(j) != Some(&':') {
                return Err("expected ':' after an object key".to_string());
            }
            j += 1;
            Some(key)
        } else {
            None
        };
        let value_start = skip_ws(chars, j);
        let value_end = skip_value(chars, value_start)?;
        items.push((key, chars[value_start..value_end].iter().collect()));
        j = skip_ws(chars, value_end);
        match chars.get(j) {
            Some(',') => j += 1,
            Some(c) if *c == close => return Ok((items, j + 1)),
            _ => return Err(format!("expected ',' or {close:?} in a JSON container")),
        }
    }
}

/// Skip a `{...}` or `[...]` container starting at `chars[i] == open`.
/// Object keys are validated as JSON strings but not otherwise inspected —
/// this is a structural skip, not a search (a caller looking for one specific
/// top-level key drives its own key loop and calls [`skip_value`] on the
/// values it does not want, one nesting level up).
///
/// `pub(crate)`: [`crate::model_view::validate_options_object`] calls this
/// directly (not through [`skip_value`]) to check that an entire
/// `opts_json` payload is structurally one JSON *object*, not merely one
/// JSON *value* of any kind — the same shared-scanner posture this
/// module's own doc comment establishes for its siblings.
pub(crate) fn skip_container(
    chars: &[char],
    i: usize,
    open: char,
    close: char,
) -> Result<usize, String> {
    debug_assert_eq!(chars.get(i), Some(&open));
    let mut j = skip_ws(chars, i + 1);
    if chars.get(j) == Some(&close) {
        return Ok(j + 1);
    }
    loop {
        if open == '{' {
            j = skip_ws(chars, j);
            let (_key, next) = parse_string(chars, j)?;
            j = skip_ws(chars, next);
            if chars.get(j) != Some(&':') {
                return Err("expected ':' after an object key".to_string());
            }
            j = skip_value(chars, j + 1)?;
        } else {
            j = skip_value(chars, j)?;
        }
        j = skip_ws(chars, j);
        match chars.get(j) {
            Some(',') => j += 1,
            Some(c) if *c == close => return Ok(j + 1),
            _ => return Err(format!("expected ',' or {close:?} in a JSON container")),
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    /// Helper: the `&[char]` form every function here takes.
    fn cs(s: &str) -> Vec<char> {
        s.chars().collect()
    }

    #[test]
    fn parse_unsigned_integer_reads_plain_decimal_values_and_reports_the_end_index() {
        let chars = cs("65536,");
        assert_eq!(parse_unsigned_integer(&chars, 0).unwrap(), (65_536, 5));
        let chars = cs("0}");
        assert_eq!(parse_unsigned_integer(&chars, 0).unwrap(), (0, 1));
        // The widest value any ceiling can carry: u64::MAX, exactly.
        let chars = cs("18446744073709551615");
        assert_eq!(
            parse_unsigned_integer(&chars, 0).unwrap(),
            (u64::MAX, chars.len())
        );
    }

    /// The BOUNDARY, not just the happy path: one past `u64::MAX` must be a
    /// clean `Err`, never a wrap or a saturate.
    #[test]
    fn parse_unsigned_integer_rejects_a_value_one_past_u64_max() {
        let chars = cs("18446744073709551616");
        let err = parse_unsigned_integer(&chars, 0).unwrap_err();
        assert!(err.contains("u64 range"), "unexpected message: {err}");
    }

    #[test]
    fn parse_unsigned_integer_rejects_negatives_fractions_exponents_and_non_numbers() {
        for bad in ["-1", "1.5", "1e6", "1E6", "\"5\"", "true", "null", ""] {
            let chars = cs(bad);
            assert!(
                parse_unsigned_integer(&chars, 0).is_err(),
                "{bad:?} must not parse as an unsigned integer"
            );
        }
    }

    /// RFC 8259 §6 forbids leading zeros; `0` alone is still legal.
    #[test]
    fn parse_unsigned_integer_rejects_leading_zeros_but_accepts_a_bare_zero() {
        assert!(parse_unsigned_integer(&cs("007"), 0).is_err());
        assert!(parse_unsigned_integer(&cs("01"), 0).is_err());
        assert_eq!(parse_unsigned_integer(&cs("0"), 0).unwrap(), (0, 1));
    }

    /// `skip_value` must get past every JSON value shape and land exactly on
    /// the character after it — checked by the character it lands on, not
    /// merely by "did not error".
    #[test]
    fn skip_value_lands_exactly_past_every_value_shape() {
        for (json, expect_tail) in [
            (r#""a string"|"#, '|'),
            (r#"{"a":{"b":[1,2,{"c":null}]}}|"#, '|'),
            (r#"[1,"two",false,[],{}]|"#, '|'),
            ("true|", '|'),
            ("false|", '|'),
            ("null|", '|'),
            ("-12.5e-3|", '|'),
        ] {
            let chars = cs(json);
            let next = skip_value(&chars, 0)
                .unwrap_or_else(|e| panic!("skip_value must handle {json:?}: {e}"));
            assert_eq!(
                chars.get(next).copied(),
                Some(expect_tail),
                "skip_value stopped at the wrong index for {json:?}"
            );
        }
    }

    /// A structural character inside string *content* must never be mistaken
    /// for the container's own delimiter — the trap a naive brace counter
    /// falls into.
    #[test]
    fn skip_value_is_not_confused_by_braces_and_quotes_inside_string_content() {
        let chars = cs(r#"{"k":"a } brace, a \" quote, a [ bracket"}|"#);
        let next = skip_value(&chars, 0).unwrap();
        assert_eq!(chars.get(next).copied(), Some('|'));
    }

    #[test]
    fn parse_string_unescapes_the_full_rfc_8259_escape_set() {
        let chars = cs(r#""a\"b\\c\/d\ne\tf\rg\bh\fiA""#);
        let (value, next) = parse_string(&chars, 0).unwrap();
        assert_eq!(value, "a\"b\\c/d\ne\tf\rg\u{8}h\u{c}iA");
        assert_eq!(next, chars.len());
    }

    #[test]
    fn parse_string_rejects_truncation_and_bad_escapes() {
        assert!(parse_string(&cs(r#""unterminated"#), 0).is_err());
        assert!(parse_string(&cs(r#""bad \q escape""#), 0).is_err());
        assert!(parse_string(&cs(r#""\u00"#), 0).is_err());
        assert!(parse_string(&cs(r#""\uZZZZ""#), 0).is_err());
        // Lone surrogate: a valid hex escape that is not a scalar value.
        assert!(parse_string(&cs(r#""\ud800""#), 0).is_err());
    }

    /// Elements come back as their own source text, in order, with nested
    /// containers kept whole — the property [`crate::transaction`] relies
    /// on to hand each `ops[]` entry straight back to [`object_fields`].
    #[test]
    fn array_elements_returns_each_element_source_in_order() {
        assert_eq!(
            array_elements(r#"[{"reset_all":{}},"two",3]"#).unwrap(),
            vec![
                r#"{"reset_all":{}}"#.to_string(),
                r#""two""#.to_string(),
                "3".to_string()
            ]
        );
        assert_eq!(array_elements("[]").unwrap(), Vec::<String>::new());
        assert_eq!(array_elements("  [ 1 , 2 ]  ").unwrap(), vec!["1", "2"]);
    }

    /// A `]` or `,` inside string content, and a nested array inside an
    /// element, must not end the element early — the trap a naive split
    /// falls into.
    #[test]
    fn array_elements_is_string_and_nesting_aware_not_a_comma_split() {
        let elements = array_elements(r#"["a ] bracket, a \" quote",[1,2],{"k":"}"}]"#).unwrap();
        assert_eq!(
            elements,
            vec![
                r#""a ] bracket, a \" quote""#.to_string(),
                "[1,2]".to_string(),
                r#"{"k":"}"}"#.to_string()
            ]
        );
    }

    #[test]
    fn array_elements_rejects_non_arrays_truncation_and_trailing_content() {
        assert!(array_elements(r#"{"ops":[]}"#).is_err());
        assert!(array_elements("[1,2").is_err());
        assert!(array_elements("[1,]").is_err());
        assert!(array_elements("[1] [2]").is_err());
        assert!(array_elements("").is_err());
    }

    /// Document order AND duplicates preserved: resolving a repeated key is
    /// the caller's job (every caller in this crate takes the last one).
    #[test]
    fn object_fields_preserves_document_order_and_duplicate_keys() {
        assert_eq!(
            object_fields(r#"{"target":"abc","text":"hi","target":"def"}"#).unwrap(),
            vec![
                ("target".to_string(), r#""abc""#.to_string()),
                ("text".to_string(), r#""hi""#.to_string()),
                ("target".to_string(), r#""def""#.to_string()),
            ]
        );
        assert_eq!(object_fields("{}").unwrap(), Vec::new());
    }

    /// Nested object/array values come back whole, so a caller can recurse
    /// into them (`off_emu:{x,y}` is exactly this case).
    #[test]
    fn object_fields_keeps_nested_container_values_whole() {
        assert_eq!(
            object_fields(r#"{"off_emu":{"x":1,"y":2},"list":[1,{"a":"}"}]}"#).unwrap(),
            vec![
                ("off_emu".to_string(), r#"{"x":1,"y":2}"#.to_string()),
                ("list".to_string(), r#"[1,{"a":"}"}]"#.to_string()),
            ]
        );
    }

    #[test]
    fn object_fields_rejects_non_objects_truncation_and_trailing_content() {
        assert!(object_fields("[1,2]").is_err());
        assert!(object_fields(r#"{"a":1"#).is_err());
        assert!(object_fields(r#"{"a":1,}"#).is_err());
        assert!(object_fields(r#"{a:1}"#).is_err());
        assert!(object_fields(r#"{"a":1} {"b":2}"#).is_err());
    }

    #[test]
    fn skip_ws_covers_exactly_the_four_rfc_8259_whitespace_characters() {
        let chars = cs(" \t\r\nx");
        assert_eq!(skip_ws(&chars, 0), 4);
        // A non-whitespace control character is NOT skipped.
        let chars = cs("\u{b}x");
        assert_eq!(skip_ws(&chars, 0), 0);
    }
}

/// Decode standard base64 (RFC 4648 §4) into bytes.
///
/// **Hand-written rather than a dependency.** This crate takes
/// dependencies through a written intake decision
/// (`docs/decisions/dep-intake-*.md`), and base64 is forty lines of
/// table lookup with no hidden corners — not a judgement call worth
/// spending that process on, and not something to add to the build
/// unilaterally in the middle of a feature.
///
/// Strict on purpose: no whitespace, no URL-safe alphabet, no missing
/// padding, no bytes after the padding. A caller sending an image has a
/// real encoder on the other end, so anything outside the standard
/// alphabet is a mistake to report rather than a dialect to guess at.
///
/// # Errors
/// A message naming what was wrong, for an input whose length is not a
/// multiple of four, that contains a character outside the alphabet, or
/// whose padding is misplaced.
pub(crate) fn decode_base64(input: &str) -> Result<Vec<u8>, String> {
    /// `A-Z a-z 0-9 + /` to their 6-bit values; 255 marks "not in the
    /// alphabet", which includes `=` (handled separately as padding).
    fn sextet(byte: u8) -> u8 {
        match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => 255,
        }
    }

    let bytes = input.as_bytes();
    if bytes.is_empty() {
        return Ok(Vec::new());
    }
    if !bytes.len().is_multiple_of(4) {
        return Err(format!(
            "base64 length {} is not a multiple of 4",
            bytes.len()
        ));
    }

    // Padding is only ever the last one or two characters.
    let pad = bytes
        .iter()
        .rev()
        .take(2)
        .take_while(|&&b| b == b'=')
        .count();
    let body = &bytes[..bytes.len() - pad];
    if body.contains(&b'=') {
        return Err("base64 has '=' before the end of the input".to_string());
    }

    let mut out = Vec::with_capacity(bytes.len() / 4 * 3);
    for (group, chunk) in body.chunks(4).enumerate() {
        let mut accumulator: u32 = 0;
        for (slot, &byte) in chunk.iter().enumerate() {
            let value = sextet(byte);
            if value == 255 {
                return Err(format!(
                    "base64 character {:?} at offset {} is not in the alphabet",
                    byte as char,
                    group * 4 + slot
                ));
            }
            accumulator = (accumulator << 6) | u32::from(value);
        }
        // A final partial group carries 2 or 3 characters; shift the
        // accumulator up so the real bytes land in the high positions.
        let missing = 4 - chunk.len();
        accumulator <<= 6 * missing;
        let full = accumulator.to_be_bytes();
        out.extend_from_slice(&full[1..4 - missing]);
    }
    Ok(out)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod base64_tests {
    use super::decode_base64;

    /// RFC 4648 §10's own test vectors, all three padding shapes.
    #[test]
    fn decodes_the_rfc_vectors() {
        for (encoded, decoded) in [
            ("", ""),
            ("Zg==", "f"),
            ("Zm8=", "fo"),
            ("Zm9v", "foo"),
            ("Zm9vYg==", "foob"),
            ("Zm9vYmE=", "fooba"),
            ("Zm9vYmFy", "foobar"),
        ] {
            assert_eq!(
                decode_base64(encoded).as_deref(),
                Ok(decoded.as_bytes()),
                "{encoded:?}"
            );
        }
    }

    /// Real binary, including the high bytes a PNG header carries --
    /// the case a text-only test would miss.
    #[test]
    fn decodes_bytes_outside_ascii() {
        assert_eq!(
            decode_base64("iVBORw0KGgo=").expect("valid"),
            vec![0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A],
            "the PNG signature round-trips"
        );
    }

    /// Strict: a dialect is a mistake to report, not to accommodate.
    #[test]
    fn refuses_what_it_does_not_accept() {
        for (input, why) in [
            ("Zm9vYg", "missing padding"),
            ("Zm9v YmFy", "embedded whitespace"),
            ("Zm9=vYmFy", "padding before the end"),
            ("Zm9-YmFy", "the URL-safe alphabet"),
            ("Zm9vYmFy=", "a length that is not a multiple of 4"),
        ] {
            assert!(decode_base64(input).is_err(), "{why} must be refused");
        }
    }
}
