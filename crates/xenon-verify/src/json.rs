//! A minimal, hand-rolled, deterministic JSON writer.
//!
//! `serde`/`serde_json` are not yet an approved workspace dependency (see
//! `docs/PROGRESS.md`'s own Blockers list: "thiserror/serde/slotmap/
//! indexmap ... each need their own intake round") -- every other JSON-
//! shaped surface in this workspace to date has been either hand-rolled or
//! entirely unimplemented (`xenon-cli`'s own `--json` is explicitly "no
//! published JSON schemas to emit yet"). This module is that hand-rolled
//! writer for SPEC-06's Report, scoped to exactly the value shapes the
//! Report schema needs (object/array/string/int/bool/null) -- no reader,
//! no `serde::Serialize` impl, nothing generic beyond that.
//!
//! Canonical-serializer discipline (spec06.tex "Report assembly order"):
//! fixed number formatting (plain decimal, no exponents, no `+`), strings
//! escaped per RFC 8259 (`"`, `\`, and control characters `< 0x20`; other
//! bytes pass through verbatim -- every string this module ever writes is
//! already valid UTF-8 Rust `String`/`str` data, so no further encoding
//! step is needed). Object key order is caller-controlled: top-level
//! Report/Diagnostic records use the *schema's* fixed field order (not
//! alphabetical -- order is semantic there, matching the Appendix E worked
//! examples byte-for-byte), while free-form maps (`detail`, hint `params`)
//! are sorted by [`JsonValue::object_sorted`] so two callers who build the
//! same logical map in a different insertion order still serialize
//! byte-identically (DX-INV-3).

/// A JSON value restricted to what the Report schema actually needs.
#[derive(Debug, Clone, PartialEq)]
pub enum JsonValue {
    Bool(bool),
    /// Every integer field in the Report schema is an EMU coordinate, a
    /// count, or a fixed-point ratio -- all representable in `i64` (the
    /// same "no floats in the wire format" discipline
    /// `xenon_layout::math::round_emu` established for geometry). A wider
    /// magnitude (Appendix E's `overlap_emu2`, i128-as-string) is out of
    /// scope for this slice's one detector and gets a `Str` when it's
    /// eventually needed, exactly as that appendix section itself directs
    /// ("i128-as-string when above i64 -- documented JSON convention").
    Int(i64),
    Str(String),
    Array(Vec<JsonValue>),
    /// Insertion-ordered key/value pairs, written in that exact order.
    /// Use [`JsonValue::object_sorted`] for free-form maps that need
    /// canonical (sorted) key order instead.
    Object(Vec<(String, JsonValue)>),
    /// This module's own top-of-file doc comment already scoped the writer
    /// to "object/array/string/int/bool/null" -- `null` was named from the
    /// start but had no caller until `placeholder-orphan`'s own
    /// `ph_idx` detail field (`xenon_core::verify::detect_placeholder_orphans`):
    /// Appendix E's detail dictionary marks `ph_idx` required
    /// (`appendix/appE.tex:364-365`, "Presence rules for all three
    /// [classes] are total"), but a real placeholder's own `p:ph@idx` is
    /// legitimately absent (a title placeholder, most commonly), and this
    /// enum has no other variant that can honestly represent "the key is
    /// present, the value is absent" -- `Int(0)` would collide with the
    /// real, distinct `idx="0"` case
    /// ([`xenon_layout::placeholder`]'s own module docs: "idx=0 is a real
    /// idx (distinct from absent)"), so it was never a safe stand-in.
    Null,
}

impl JsonValue {
    pub fn str(s: impl Into<String>) -> JsonValue {
        JsonValue::Str(s.into())
    }

    /// Build an object whose keys are sorted lexicographically by byte
    /// value before writing -- the canonical form for maps with no
    /// semantic field order (`detail`, hint `params`).
    #[must_use]
    pub fn object_sorted(mut pairs: Vec<(String, JsonValue)>) -> JsonValue {
        pairs.sort_by(|a, b| a.0.cmp(&b.0));
        JsonValue::Object(pairs)
    }

    /// Render to a canonical JSON string (no insignificant whitespace).
    #[must_use]
    pub fn to_canonical_string(&self) -> String {
        let mut out = String::new();
        self.write(&mut out);
        out
    }

    fn write(&self, out: &mut String) {
        match self {
            JsonValue::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            JsonValue::Int(n) => {
                // Plain decimal, no leading `+`, no exponent -- `i64`'s own
                // `Display` already satisfies that; spelled out so the
                // "fixed number formatting" rule has one enforcement site.
                out.push_str(&n.to_string());
            }
            JsonValue::Str(s) => write_escaped_string(s, out),
            JsonValue::Array(items) => {
                out.push('[');
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    item.write(out);
                }
                out.push(']');
            }
            JsonValue::Object(pairs) => {
                out.push('{');
                for (i, (key, value)) in pairs.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    write_escaped_string(key, out);
                    out.push(':');
                    value.write(out);
                }
                out.push('}');
            }
            JsonValue::Null => out.push_str("null"),
        }
    }
}

/// RFC 8259 §7 string escaping: `"`, `\`, and control characters
/// (`U+0000..=U+001F`) are escaped; everything else (including all
/// non-ASCII UTF-8) passes through verbatim -- valid per spec and avoids
/// inventing a `\uXXXX` encoder this workspace has no other use for yet.
fn write_escaped_string(s: &str, out: &mut String) {
    out.push('"');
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
    out.push('"');
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn scalars_render_plainly() {
        assert_eq!(JsonValue::Bool(true).to_canonical_string(), "true");
        assert_eq!(JsonValue::Bool(false).to_canonical_string(), "false");
        assert_eq!(JsonValue::Int(0).to_canonical_string(), "0");
        assert_eq!(JsonValue::Int(-91_440).to_canonical_string(), "-91440");
        assert_eq!(JsonValue::str("hi").to_canonical_string(), "\"hi\"");
        assert_eq!(JsonValue::Null.to_canonical_string(), "null");
    }

    #[test]
    fn null_is_distinct_from_int_zero_in_an_object() {
        // The exact case `JsonValue::Null`'s own doc comment names:
        // `ph_idx` absent must never collide with the real `idx="0"` case.
        let absent = JsonValue::Object(vec![("ph_idx".to_string(), JsonValue::Null)]);
        let present_zero = JsonValue::Object(vec![("ph_idx".to_string(), JsonValue::Int(0))]);
        assert_eq!(absent.to_canonical_string(), r#"{"ph_idx":null}"#);
        assert_eq!(present_zero.to_canonical_string(), r#"{"ph_idx":0}"#);
        assert_ne!(absent, present_zero);
    }

    #[test]
    fn strings_escape_quotes_backslashes_and_control_chars() {
        let s = JsonValue::str("a\"b\\c\nd\te\u{1}f");
        assert_eq!(s.to_canonical_string(), "\"a\\\"b\\\\c\\nd\\te\\u0001f\"");
    }

    #[test]
    fn object_preserves_caller_given_key_order() {
        let obj = JsonValue::Object(vec![
            ("z".to_string(), JsonValue::Int(1)),
            ("a".to_string(), JsonValue::Int(2)),
        ]);
        assert_eq!(obj.to_canonical_string(), r#"{"z":1,"a":2}"#);
    }

    #[test]
    fn object_sorted_ignores_insertion_order() {
        let a = JsonValue::object_sorted(vec![
            ("z".to_string(), JsonValue::Int(1)),
            ("a".to_string(), JsonValue::Int(2)),
        ]);
        let b = JsonValue::object_sorted(vec![
            ("a".to_string(), JsonValue::Int(2)),
            ("z".to_string(), JsonValue::Int(1)),
        ]);
        assert_eq!(a.to_canonical_string(), b.to_canonical_string());
        assert_eq!(a.to_canonical_string(), r#"{"a":2,"z":1}"#);
    }

    #[test]
    fn array_and_nested_object_round_trip_structurally() {
        let v = JsonValue::Array(vec![
            JsonValue::Int(1),
            JsonValue::Object(vec![("k".to_string(), JsonValue::str("v"))]),
        ]);
        assert_eq!(v.to_canonical_string(), r#"[1,{"k":"v"}]"#);
    }
}
