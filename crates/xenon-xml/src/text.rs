//! `element_text`: the loss-free text projection of one element.
//!
//! SPEC-01 §"TextBody invariants": `Run.text` is "the decoded XML text
//! content with entity references resolved" — the lift-side decode for
//! `a:t` and its relatives. The projection is defined only when every
//! child of the element is character data: text runs, CDATA sections, and
//! references (the five built-ins plus character references; the SEC-REQ-2
//! guard has already rejected DTDs and custom entities before any tree
//! exists). Structured children — elements, comments, PIs — have no
//! loss-free string form, so they return [`TextError::UnsupportedChild`]
//! and the caller keeps the element byte-opaque instead (the zero-silent-
//! loss posture: never project away bytes).
//!
//! Nothing here trims or normalizes: leading/trailing whitespace and the
//! source's NFC/NFD state survive exactly (`xml:space` needs no handling
//! on the read side because the parse never trimmed in the first place).

use crate::rawtree::{RawKind, RawTree};

use quick_xml::escape::unescape;

/// Why an element has no loss-free text projection (typed, total —
/// IO-REQ-15 posture: the caller diagnoses and preserves, never panics).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TextError {
    /// The target node is not an element.
    NotElement,
    /// A child is not character data (element, comment, PI, …); projecting
    /// it to a string would drop bytes.
    UnsupportedChild {
        /// Arena index of the offending child.
        node: usize,
    },
    /// Character data that does not decode (invalid UTF-8 or a reference
    /// quick-xml cannot resolve — rare post-guard, but total).
    Decode {
        /// Human-readable detail (diagnostic text, not an output path).
        detail: String,
    },
}

impl core::fmt::Display for TextError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            TextError::NotElement => write!(f, "text projection of a non-element node"),
            TextError::UnsupportedChild { node } => {
                write!(f, "structured child (node {node}) has no text projection")
            }
            TextError::Decode { detail } => write!(f, "text does not decode: {detail}"),
        }
    }
}

impl std::error::Error for TextError {}

/// Decode one attribute value (the raw bytes between the quotes, refs
/// unexpanded — `RawAttr::value_raw`) into its authored string form.
/// Same decode rules as element text; same totality posture.
pub fn attr_value(raw: &[u8]) -> Result<String, TextError> {
    let s = core::str::from_utf8(raw).map_err(|e| TextError::Decode {
        detail: e.to_string(),
    })?;
    let decoded = unescape(s).map_err(|e| TextError::Decode {
        detail: e.to_string(),
    })?;
    Ok(decoded.into_owned())
}

/// The `<![CDATA[` prefix length.
const CDATA_OPEN: usize = 9;
/// The `]]>` suffix length.
const CDATA_CLOSE: usize = 3;

/// Decode one element's text content (SPEC-01 TextBody rule; see the
/// module docs for the exact contract).
pub fn element_text(tree: &RawTree, element: usize) -> Result<String, TextError> {
    let children: &[usize] = match &tree.node(element).kind {
        RawKind::Element { children, .. } => children,
        _ => return Err(TextError::NotElement),
    };

    let mut out = String::new();
    for &child in children {
        let node = tree.node(child);
        let raw = tree.bytes(node.span);
        match node.kind {
            RawKind::Text | RawKind::Ref => {
                let s = core::str::from_utf8(raw).map_err(|e| TextError::Decode {
                    detail: e.to_string(),
                })?;
                let decoded = unescape(s).map_err(|e| TextError::Decode {
                    detail: e.to_string(),
                })?;
                out.push_str(&decoded);
            }
            RawKind::CData => {
                // Span includes the `<![CDATA[` … `]]>` markers; the
                // content between them is literal by definition.
                let inner = raw
                    .get(CDATA_OPEN..raw.len().saturating_sub(CDATA_CLOSE))
                    .unwrap_or(&[]);
                let s = core::str::from_utf8(inner).map_err(|e| TextError::Decode {
                    detail: e.to_string(),
                })?;
                out.push_str(s);
            }
            RawKind::Element { .. } | RawKind::Comment | RawKind::Pi | RawKind::Decl => {
                return Err(TextError::UnsupportedChild { node: child })
            }
        }
    }
    Ok(out)
}
