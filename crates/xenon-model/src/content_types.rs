//! `[Content_Types].xml` map + IO-A8 resolution (SPEC-03).
//!
//! Both maps are built at open from the parsed part (through the xenon-xml
//! front door); rows are preserved verbatim and in file order — the part
//! itself round-trips as a clean part's raw bytes unless structurally
//! mutated (IO-REQ-8), so this map is a *lookup* structure, never a
//! re-emission source. Resolution is IO-A8: Overrides win over Defaults
//! (OPC rule); extension matching against Defaults is the single
//! case-insensitive comparison (SPEC-03 §"Part-name normalization");
//! everything else is `Unknown` — part preserved, role from rels if known,
//! unknown+unreferenced = opaque baggage (kept).

use crate::diag::Diagnostic;
use xenon_xml::rawtree::{RawKind, RawTree};

/// One `<Default Extension=… ContentType=…/>` row, verbatim, file order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CtDefault {
    /// Extension as authored (case preserved; matching is ASCII
    /// case-insensitive per OPC).
    pub extension: String,
    /// Declared content type, verbatim.
    pub content_type: String,
}

/// One `<Override PartName=… ContentType=…/>` row, verbatim, file order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CtOverride {
    /// Part name as authored (leading `/` form).
    pub part_name: String,
    /// Declared content type, verbatim.
    pub content_type: String,
}

/// How IO-A8 resolved a part name (the `Ct` of the pseudocode, with the
/// winning rule made explicit for the A14 both-facts-recorded posture).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CtResolution<'a> {
    /// An Override row matched the part name (Overrides win, OPC rule).
    Override(&'a str),
    /// A Default row matched the extension (ASCII case-insensitive).
    Default(&'a str),
    /// No mapping: part preserved; role comes from rels if known.
    Unknown,
}

impl<'a> CtResolution<'a> {
    /// The resolved content type, if any.
    pub fn content_type(&self) -> Option<&'a str> {
        match self {
            CtResolution::Override(ct) | CtResolution::Default(ct) => Some(ct),
            CtResolution::Unknown => None,
        }
    }
}

/// The content-type map: defaults + overrides (SPEC-03 data-structure
/// table), rows verbatim in file order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ContentTypeMap {
    defaults: Vec<CtDefault>,
    overrides: Vec<CtOverride>,
}

impl ContentTypeMap {
    /// Build the map from a parsed `[Content_Types].xml` tree.
    ///
    /// Tolerant walk (IO-REQ-15 posture): rows missing a required
    /// attribute or carrying non-UTF-8 values are skipped with an
    /// `invalid-value` diagnostic; unknown children are ignored for lookup
    /// (the part's bytes are the round-trip authority, not this map).
    /// Duplicate Defaults for one extension (the IO-A8 edge rule pins the
    /// case-differing form): first wins, both rows preserved, diagnostic.
    /// Duplicate Overrides resolve first-wins (same tie-break direction as
    /// IO-A1's, documented — the spec pins no separate rule).
    pub fn from_tree(tree: &RawTree) -> (ContentTypeMap, Vec<Diagnostic>) {
        let mut map = ContentTypeMap::default();
        let mut diags = Vec::new();

        let children: &[usize] = match &tree.root().kind {
            RawKind::Element { children, .. } => children,
            // Unreachable: RawTree's root is an element by construction.
            _ => return (map, diags),
        };

        for &child in children {
            let (name, attrs) = match &tree.node(child).kind {
                RawKind::Element { name, attrs, .. } => (name, attrs),
                _ => continue,
            };
            match local_name(name) {
                b"Default" => {
                    let ext = attr_utf8(attrs, b"Extension");
                    let ct = attr_utf8(attrs, b"ContentType");
                    match (ext, ct) {
                        (Some(extension), Some(content_type)) => {
                            if map
                                .defaults
                                .iter()
                                .any(|d| d.extension.eq_ignore_ascii_case(&extension))
                            {
                                diags.push(Diagnostic::DuplicateDefault {
                                    extension: extension.clone(),
                                });
                            }
                            map.defaults.push(CtDefault {
                                extension,
                                content_type,
                            });
                        }
                        _ => diags.push(Diagnostic::InvalidValue {
                            detail: String::from(
                                "content-types Default row missing Extension/ContentType",
                            ),
                        }),
                    }
                }
                b"Override" => {
                    let part = attr_utf8(attrs, b"PartName");
                    let ct = attr_utf8(attrs, b"ContentType");
                    match (part, ct) {
                        (Some(part_name), Some(content_type)) => {
                            map.overrides.push(CtOverride {
                                part_name,
                                content_type,
                            });
                        }
                        _ => diags.push(Diagnostic::InvalidValue {
                            detail: String::from(
                                "content-types Override row missing PartName/ContentType",
                            ),
                        }),
                    }
                }
                _ => {}
            }
        }

        (map, diags)
    }

    /// The Default rows, verbatim, file order.
    pub fn defaults(&self) -> &[CtDefault] {
        &self.defaults
    }

    /// The Override rows, verbatim, file order.
    pub fn overrides(&self) -> &[CtOverride] {
        &self.overrides
    }

    /// IO-A8 `content_type_of`: Overrides win over Defaults; extension
    /// matching is ASCII case-insensitive (the single case-insensitive
    /// comparison); no match is `Unknown` (part preserved regardless).
    pub fn content_type_of(&self, part_name: &str) -> CtResolution<'_> {
        // Override match: part names compare byte-wise here (SPEC-03
        // §"Part-name normalization": case preserved and significant for
        // parts; %-sequences never decoded). First row wins (tie-break).
        if let Some(o) = self.overrides.iter().find(|o| o.part_name == part_name) {
            return CtResolution::Override(&o.content_type);
        }
        if let Some(ext) = extension_of(part_name) {
            // First matching row in file order wins (IO-A8 edge rule).
            if let Some(d) = self
                .defaults
                .iter()
                .find(|d| d.extension.eq_ignore_ascii_case(ext))
            {
                return CtResolution::Default(&d.content_type);
            }
        }
        CtResolution::Unknown
    }
}

/// Element-local name: bytes after the last `:` (prefix stripped).
fn local_name(name: &[u8]) -> &[u8] {
    match name.iter().rposition(|&b| b == b':') {
        Some(colon) => name.get(colon + 1..).unwrap_or(b""),
        None => name,
    }
}

/// Attribute value as UTF-8, verbatim (raw bytes, unexpanded — IO-REQ-25).
fn attr_utf8(attrs: &[xenon_xml::rawtree::RawAttr], name: &[u8]) -> Option<String> {
    attrs
        .iter()
        .find(|a| a.name == name)
        .and_then(|a| String::from_utf8(a.value_raw.clone()).ok())
}

/// The extension of a part name: bytes after the last `.` of the final
/// segment; `None` when the segment has no dot (or ends with one).
fn extension_of(part_name: &str) -> Option<&str> {
    let file = part_name.rsplit('/').next().unwrap_or(part_name);
    match file.rsplit_once('.') {
        Some((_, ext)) if !ext.is_empty() => Some(ext),
        _ => None,
    }
}
