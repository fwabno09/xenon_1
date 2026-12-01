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
//!
//! [`append_override`] is this module's first WRITE path (as of
//! `xenon_model::edit::add_slide_and_reserialize`, this crate's first
//! primitive that creates a brand-new part needing its own fresh
//! content-type declaration): every function above it only ever reads an
//! already-parsed [`ContentTypeMap`] built once at package open. See that
//! function's own module-level doc comment for why an explicit `Override`
//! is written at all rather than relying on the generic `Default
//! Extension="xml"` row every real `corpus/00_smoke` fixture also carries
//! (every *slide* part gets its own `Override` regardless — confirmed
//! directly against real fixture bytes before writing this, not assumed),
//! and [`append_override`]'s own doc comment for exactly how little of the
//! part this touches.

use crate::diag::{Diagnostic, InvalidValueHandling};
use xenon_xml::rawtree::{RawKind, RawTree};

/// The one OPC member with a fixed name and no part form — used as the
/// `part` field of this module's own `invalid-value` diagnostics (a
/// malformed row here is an anomaly *of* `[Content_Types].xml` itself,
/// not of any part it declares).
const CONTENT_TYPES_PART: &str = "[Content_Types].xml";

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
    /// Is some `Default` row already claiming this extension?
    ///
    /// ASCII-case-insensitive, matching this map's own resolution rule.
    #[must_use]
    pub fn has_default_for(&self, extension: &str) -> bool {
        self.defaults
            .iter()
            .any(|d| d.extension.eq_ignore_ascii_case(extension))
    }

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
                        // `attr` names the first missing/undecodable
                        // required attribute in ECMA declaration order
                        // (unprefixed path — the content-types vocabulary
                        // is authored in the default namespace, no
                        // prefix); `raw: ""` because `attr_utf8`'s `None`
                        // covers absent and non-UTF-8 alike, so no usable
                        // authored value exists to carry.
                        (ext, _) => diags.push(Diagnostic::InvalidValue {
                            part: CONTENT_TYPES_PART.to_string(),
                            attr: if ext.is_none() {
                                "Default/@Extension".to_string()
                            } else {
                                "Default/@ContentType".to_string()
                            },
                            raw: String::new(),
                            handling: InvalidValueHandling::ElementSkipped,
                            clamped_to: None,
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
                        // Same first-missing-attribute naming rule as the
                        // Default arm above.
                        (part, _) => diags.push(Diagnostic::InvalidValue {
                            part: CONTENT_TYPES_PART.to_string(),
                            attr: if part.is_none() {
                                "Override/@PartName".to_string()
                            } else {
                                "Override/@ContentType".to_string()
                            },
                            raw: String::new(),
                            handling: InvalidValueHandling::ElementSkipped,
                            clamped_to: None,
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

// ------------------------------------------------------------ write path

/// Append one new `<Override PartName="…" ContentType="…"/>` as the new
/// LAST child of `[Content_Types].xml`'s own root `Types` element — this
/// module's own doc comment above states why this exists at all
/// (`xenon_model::edit::add_slide_and_reserialize`'s own fresh slide
/// part). A pure splice over `tree`'s own ORIGINAL source bytes
/// ([`RawTree::src`]): every byte up to the root element's own closing
/// tag (or, for a self-closing `<Types .../>` root — never actually
/// observed in any real `[Content_Types].xml`, since every real package
/// carries at least the two `Default` rows, but handled anyway, REL-REQ-5
/// — converted to expanded form first) is copied verbatim, the new
/// `Override` bytes are inserted, then the closing tag and everything
/// after it (including a trailing newline, if the original had one) —
/// mirrors `xenon_model::emit::wrap_element`'s own self-closing-form
/// handling, independently reimplemented here (not shared: this module
/// has no dependency on `xenon_model::emit` today, and one ~20-line
/// function is not reason enough to introduce one — the same
/// "independently duplicated rather than newly shared" posture
/// `xenon_model::emit::underline_kind_str`'s own doc comment already
/// takes for a comparably small, comparably duplicated concern). Unlike
/// every shape-tree write path in `xenon_model::emit`, this needs no
/// `LiftedPart`/typed-child/`UnknownBag` merge at all: `[Content_Types].xml`
/// has no lifted model in this crate, and a plain "one new child appended
/// at the end" edit has nothing to merge or re-anchor.
///
/// `part_name`/`content_type` are written verbatim between the new
/// element's own double quotes, UNESCAPED — correct because the one real
/// call site (`add_slide_and_reserialize`) only ever passes a part name
/// built from a decimal digit string (`format!("/ppt/slides/slide{n}.xml")`)
/// and one of this crate's own fixed ECMA content-type constants, neither
/// of which can ever contain `"`, `<`, or `&`. A future caller passing
/// genuinely arbitrary text here would need to escape it first — this
/// function does not do that on a caller's behalf, stated here rather
/// than silently assumed safe for every possible input.
///
/// Prefixed with `"\n  "` (newline + 2-space indent) before splicing —
/// cosmetic only (element WHITESPACE is never significant to an XML
/// parser, so an unindented insert would already be equally well-formed
/// and equally correct), matching every real `corpus/00_smoke/*.pptx`
/// fixture's own one-row-per-line, 2-space-indented `[Content_Types].xml`
/// style, so a human opening the edited file sees a normally-formatted
/// row, not one crammed onto the closing tag's own line.
pub fn append_override(tree: &RawTree, part_name: &str, content_type: &str) -> Vec<u8> {
    let elem = format!("\n  <Override PartName=\"{part_name}\" ContentType=\"{content_type}\"/>");
    append_last_child(tree, tree.root_index(), elem.as_bytes())
}

/// Add a `Default` row for `extension`, unless one is already there.
///
/// Media parts are covered by extension rather than one Override each —
/// that is what `Default` is for, and it is how every authoring tool
/// writes images. Adding a second row for an extension already covered
/// would be a `DuplicateDefault` diagnostic on the next read, so this
/// checks first and returns the document unchanged when there is
/// nothing to add.
///
/// The extension is matched ASCII-case-insensitively, the same rule
/// [`ContentTypeMap`]'s own resolution uses.
pub fn append_default_if_absent(tree: &RawTree, extension: &str, content_type: &str) -> Vec<u8> {
    let (map, _diags) = ContentTypeMap::from_tree(tree);
    if map.has_default_for(extension) {
        return tree.src().to_vec();
    }
    let elem = format!(
        r#"
  <Default Extension="{extension}" ContentType="{content_type}"/>"#
    );
    append_last_child(tree, tree.root_index(), elem.as_bytes())
}

/// Remove the `Override` row naming `part_name`, if there is one.
///
/// The counterpart of [`append_override`], for a part being deleted from
/// the package. An override left behind pointing at a part that no longer
/// exists is the kind of inconsistency a validator rejects and a renderer
/// silently tolerates -- so the two have to move together.
///
/// A package with no such row comes back unchanged: the target state
/// ("nothing claims a content type for this part") already holds, and
/// there is nothing to splice out.
pub fn remove_override(tree: &RawTree, part_name: &str) -> Vec<u8> {
    let src = tree.src();
    let RawKind::Element { children, .. } = &tree.node(tree.root_index()).kind else {
        return src.to_vec();
    };
    let target = children.iter().copied().find(|&c| {
        let RawKind::Element { name, attrs, .. } = &tree.node(c).kind else {
            return false;
        };
        local_name(name) == b"Override"
            && attrs
                .iter()
                .any(|a| local_name(&a.name) == b"PartName" && a.value_raw == part_name.as_bytes())
    });
    let Some(node) = target else {
        return src.to_vec();
    };
    let span = tree.node(node).span;
    let mut out = Vec::with_capacity(src.len());
    out.extend_from_slice(&src[..span.start]);
    out.extend_from_slice(&src[span.end..]);
    out
}

/// Splice `insert_bytes` in as a new LAST child of the element at
/// `elem_node`, operating directly on `tree`'s own original whole-document
/// byte buffer at a single insertion offset rather than reconstructing the
/// document level by level — see [`append_override`]'s own doc comment for
/// why that is sufficient (and correct) for every caller in this module.
fn append_last_child(tree: &RawTree, elem_node: usize, insert_bytes: &[u8]) -> Vec<u8> {
    let src = tree.src();
    let RawKind::Element {
        start_tag,
        end_tag,
        empty_form,
        name,
        ..
    } = &tree.node(elem_node).kind
    else {
        // Unreachable on any node index this function is ever handed (its
        // one caller always passes `tree.root_index()`, which is an
        // element by construction) — total rather than panicking
        // (REL-REQ-5).
        return src.to_vec();
    };
    if *empty_form {
        let tag_bytes = tree.bytes(*start_tag);
        let close_at = start_tag.start + tag_bytes.len().saturating_sub(2);
        let mut out = Vec::with_capacity(src.len() + insert_bytes.len() + name.len() + 3);
        out.extend_from_slice(&src[..close_at]);
        out.push(b'>');
        out.extend_from_slice(insert_bytes);
        out.extend_from_slice(b"</");
        out.extend_from_slice(name);
        out.push(b'>');
        out.extend_from_slice(&src[start_tag.start + tag_bytes.len()..]);
        out
    } else {
        let end = end_tag.unwrap_or(*start_tag);
        // Trim trailing whitespace-only bytes off the "before" slice
        // (e.g. the "\n  " every real fixture authors right before its
        // own closing tag) and let them follow `insert_bytes` instead of
        // precede it -- purely a relocation of already-present bytes
        // (nothing fabricated, nothing dropped), but it means
        // `insert_bytes`' own leading `"\n  "` (see `append_override`'s
        // own doc comment) lands directly after the PREVIOUS sibling's
        // own closing `/>` rather than after an orphaned blank line, so
        // the appended row reads as a normally-indented line, and the
        // ORIGINAL pre-closing-tag whitespace still ends up exactly where
        // it always was: immediately before the closing tag.
        let trimmed_end = {
            let mut i = end.start;
            while i > start_tag.end && src[i - 1].is_ascii_whitespace() {
                i -= 1;
            }
            i
        };
        let mut out = Vec::with_capacity(src.len() + insert_bytes.len());
        out.extend_from_slice(&src[..trimmed_end]);
        out.extend_from_slice(insert_bytes);
        out.extend_from_slice(&src[trimmed_end..]);
        out
    }
}
