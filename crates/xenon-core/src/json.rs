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

    #[test]
    fn skip_ws_covers_exactly_the_four_rfc_8259_whitespace_characters() {
        let chars = cs(" \t\r\nx");
        assert_eq!(skip_ws(&chars, 0), 4);
        // A non-whitespace control character is NOT skipped.
        let chars = cs("\u{b}x");
        assert_eq!(skip_ws(&chars, 0), 0);
    }
}
