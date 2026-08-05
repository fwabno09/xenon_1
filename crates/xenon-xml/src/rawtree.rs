//! `RawTree`: the raw, span-preserving parse layer over quick-xml.
//!
//! SPEC-02 crate reference (`xenon-xml`): "the RawTree type for UnknownBag
//! storage (ordered children, attr order preserved, namespace decls
//! verbatim)". SPEC-03 IO-REQ-25: `expand_empty_elements=false` so `<a/>`
//! vs `<a></a>` is preserved as read; root namespace declarations captured
//! verbatim; unknown nodes/attributes capturable as raw bytes with anchors.
//! SPEC-03 IO-REQ-12/13: namespace-preserving parse; trees are materialized
//! lazily by the *caller* (`Part.xml: OnceCell<RawTree>` lives in the opc
//! layer) — this module only turns bytes into one tree.
//!
//! Every node records its exact byte span in the source; an element
//! additionally records its start-tag and end-tag spans. Invariant (pinned
//! by the splice-identity tests): the spans tile the document — start tag +
//! children + end tag reproduce the element byte-for-byte, and the
//! top-level nodes reproduce the part. That tiling is what the dirty-part
//! writer's anchor merge (App K B.47 `emit_children`) consumes.
//!
//! The SEC-REQ-2 guard is the enforced front door: [`RawTree::parse`] runs
//! [`guard_scan`] first and refuses to hand quick-xml any bytes the guard
//! rejects. Nothing here expands references (`&amp;`, `&#65;`, …) — they
//! are stored as [`RawKind::Ref`] nodes with their source bytes.

use crate::guard::{guard_scan, GuardReport, GuardViolation, XmlLimits};

use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;

/// Half-open byte range `[start, end)` into the tree's source bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    /// Byte offset of the first byte.
    pub start: usize,
    /// Byte offset one past the last byte.
    pub end: usize,
}

impl Span {
    /// Length in bytes.
    pub fn len(&self) -> usize {
        self.end.saturating_sub(self.start)
    }

    /// True when the span covers no bytes.
    pub fn is_empty(&self) -> bool {
        self.end <= self.start
    }
}

/// One attribute, verbatim: name bytes including any prefix, value bytes
/// exactly as authored (still escaped — nothing is expanded, SEC-REQ-2
/// posture). Order within [`RawKind::Element::attrs`] is document order
/// (IO-REQ-25 / SPEC-02 "attr order preserved").
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawAttr {
    /// Attribute name as written (e.g. `xmlns:a`, `r:id`).
    pub name: Vec<u8>,
    /// Raw value bytes between the quotes, unexpanded.
    pub value_raw: Vec<u8>,
}

/// Node payload. Non-element kinds carry no data beyond the node's span —
/// the span *is* the content (raw bytes, IO-REQ-25 "no normalization").
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RawKind {
    /// An element. `empty_form` distinguishes `<a/>` (true) from
    /// `<a></a>` (false) — IO-REQ-25's empty-form preservation.
    Element {
        /// Tag name as written, prefix included.
        name: Vec<u8>,
        /// Attributes in document order, verbatim.
        attrs: Vec<RawAttr>,
        /// True iff authored in the self-closing form.
        empty_form: bool,
        /// Span of `<name …>` (for empty form: the whole `<name …/>`).
        start_tag: Span,
        /// Span of `</name>`; `None` iff `empty_form`.
        end_tag: Option<Span>,
        /// Child node indices in document order.
        children: Vec<usize>,
    },
    /// Character data between markup (escaped text run, refs excluded).
    Text,
    /// A `<![CDATA[…]]>` section.
    CData,
    /// A `<!-- … -->` comment.
    Comment,
    /// A processing instruction `<?target …?>`.
    Pi,
    /// The XML declaration `<?xml …?>`.
    Decl,
    /// A general or character reference (`&amp;`, `&#x1F600;`, …) kept
    /// verbatim — the guard already vetted it; it is never expanded here.
    Ref,
}

/// One parsed node: its kind and its exact source span.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawNode {
    /// Full extent of the node in the source bytes.
    pub span: Span,
    /// Payload.
    pub kind: RawKind,
}

/// Typed parse-layer error (IO-REQ-15: never panic — malformed parts are
/// diagnosed by the caller per SPEC-03's recoverable class).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum XmlError {
    /// The SEC-REQ-2 front door refused the bytes; quick-xml never ran.
    Guard(GuardViolation),
    /// The bytes passed the guard but quick-xml found them ill-formed
    /// (e.g. mismatched end-tag names — documented out of guard scope).
    Parse {
        /// Byte offset quick-xml reported for the breakage.
        offset: usize,
        /// Human-readable detail (diagnostic text, not an output path).
        detail: String,
    },
}

impl core::fmt::Display for XmlError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            XmlError::Guard(v) => write!(f, "hardening guard rejected input: {v:?}"),
            XmlError::Parse { offset, detail } => {
                write!(f, "malformed XML at byte {offset}: {detail}")
            }
        }
    }
}

impl std::error::Error for XmlError {}

impl From<GuardViolation> for XmlError {
    fn from(v: GuardViolation) -> Self {
        XmlError::Guard(v)
    }
}

/// The raw, span-preserving tree of one XML part.
#[derive(Debug, Clone)]
pub struct RawTree {
    /// Owned copy of the parsed bytes (spans index into this; `Part.bytes`
    /// in the opc layer stays the serialization authority, IO-REQ-6).
    src: Vec<u8>,
    /// Arena of nodes; indices are stable, document order by construction.
    nodes: Vec<RawNode>,
    /// Top-level items in document order: prolog (decl/PIs/comments/
    /// whitespace), the root element, epilog.
    top: Vec<usize>,
    /// Index of the root element within `nodes`.
    root: usize,
    /// What the front-door guard observed on the clean scan.
    report: GuardReport,
}

impl RawTree {
    /// Parse one part's bytes into a `RawTree`.
    ///
    /// Front door first (SEC-REQ-2): [`guard_scan`] must accept the bytes;
    /// its violations return as [`XmlError::Guard`] and quick-xml is never
    /// invoked on refused input. quick-xml then runs in raw-event mode with
    /// `expand_empty_elements=false` (IO-REQ-25) and end-name checking on;
    /// its failures surface as [`XmlError::Parse`]. The DM-REQ-19 node
    /// ceiling binds a second time on materialized nodes (quick-xml splits
    /// text at references, so the materialized count can exceed the guard's
    /// run-level count).
    pub fn parse(bytes: &[u8], limits: &XmlLimits) -> Result<RawTree, XmlError> {
        // XML 1.0 Appendix F: a leading UTF-8 BOM is a valid encoding
        // signature, not part of the document's own character stream --
        // real-world files (e.g. Apache POI's own test corpus) emit one.
        // Stripped once, here, before anything else sees `bytes`, so the
        // guard scan, quick-xml's byte offsets, and `src` all stay aligned
        // to the same (stripped) slice.
        let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);

        let report = guard_scan(bytes, limits)?;

        let mut reader = Reader::from_reader(bytes);
        let config = reader.config_mut();
        // IO-REQ-25: <a/> vs <a></a> preserved as read.
        config.expand_empty_elements = false;
        // Guard scope note: end-tag *name* matching is this parser's job.
        config.check_end_names = true;
        // Raw fidelity: never trim text.
        config.trim_text_start = false;
        config.trim_text_end = false;

        let mut nodes: Vec<RawNode> = Vec::new();
        let mut top: Vec<usize> = Vec::new();
        // Open-element stack: indices into `nodes`.
        let mut stack: Vec<usize> = Vec::new();
        let mut root: Option<usize> = None;

        loop {
            let start = clamp_pos(reader.buffer_position());
            let event = match reader.read_event() {
                Ok(event) => event,
                Err(e) => {
                    return Err(XmlError::Parse {
                        offset: clamp_pos(reader.error_position()),
                        detail: e.to_string(),
                    })
                }
            };
            let end = clamp_pos(reader.buffer_position());
            let span = Span { start, end };

            match event {
                Event::Start(ref tag) => {
                    let node = RawNode {
                        span, // end patched when the end tag arrives
                        kind: RawKind::Element {
                            name: tag.name().as_ref().to_vec(),
                            attrs: read_attrs(tag, start)?,
                            empty_form: false,
                            start_tag: span,
                            end_tag: None,
                            children: Vec::new(),
                        },
                    };
                    let idx = push_node(&mut nodes, &mut top, &stack, node, limits, start)?;
                    if stack.is_empty() {
                        root.get_or_insert(idx);
                    }
                    stack.push(idx);
                }
                Event::End(_) => {
                    let idx = stack.pop().ok_or(XmlError::Parse {
                        offset: start,
                        detail: String::from("end tag without open element"),
                    })?;
                    if let Some(RawNode {
                        span: node_span,
                        kind: RawKind::Element { end_tag, .. },
                    }) = nodes.get_mut(idx)
                    {
                        *end_tag = Some(span);
                        node_span.end = span.end;
                    }
                }
                Event::Empty(ref tag) => {
                    let node = RawNode {
                        span,
                        kind: RawKind::Element {
                            name: tag.name().as_ref().to_vec(),
                            attrs: read_attrs(tag, start)?,
                            empty_form: true,
                            start_tag: span,
                            end_tag: None,
                            children: Vec::new(),
                        },
                    };
                    let idx = push_node(&mut nodes, &mut top, &stack, node, limits, start)?;
                    if stack.is_empty() {
                        root.get_or_insert(idx);
                    }
                }
                Event::Text(_) => {
                    push_leaf(&mut nodes, &mut top, &stack, span, RawKind::Text, limits)?;
                }
                Event::GeneralRef(_) => {
                    push_leaf(&mut nodes, &mut top, &stack, span, RawKind::Ref, limits)?;
                }
                Event::CData(_) => {
                    push_leaf(&mut nodes, &mut top, &stack, span, RawKind::CData, limits)?;
                }
                Event::Comment(_) => {
                    push_leaf(&mut nodes, &mut top, &stack, span, RawKind::Comment, limits)?;
                }
                Event::Decl(_) => {
                    push_leaf(&mut nodes, &mut top, &stack, span, RawKind::Decl, limits)?;
                }
                Event::PI(_) => {
                    push_leaf(&mut nodes, &mut top, &stack, span, RawKind::Pi, limits)?;
                }
                // Unreachable post-guard (DTDs die at the front door);
                // typed anyway — defense in depth, never a panic.
                Event::DocType(_) => {
                    return Err(XmlError::Guard(GuardViolation::DtdForbidden {
                        offset: start,
                    }))
                }
                Event::Eof => break,
            }
        }

        // Both are guard-guaranteed; keep the parser honest about it.
        if !stack.is_empty() {
            return Err(XmlError::Parse {
                offset: bytes.len(),
                detail: String::from("unclosed element at end of input"),
            });
        }
        let root = root.ok_or(XmlError::Parse {
            offset: bytes.len(),
            detail: String::from("no root element"),
        })?;

        Ok(RawTree {
            src: bytes.to_vec(),
            nodes,
            top,
            root,
            report,
        })
    }

    /// The parsed source bytes (a copy owned by the tree).
    pub fn src(&self) -> &[u8] {
        &self.src
    }

    /// Raw bytes of a span. Out-of-range spans yield the empty slice
    /// (total function — spans handed out by this tree are always valid).
    pub fn bytes(&self, span: Span) -> &[u8] {
        self.src.get(span.start..span.end).unwrap_or(&[])
    }

    /// Node by arena index (document order).
    ///
    /// # Panics
    /// On an out-of-range index — indices come from this tree's own
    /// `children` / `top_level` / `root_index`, which are always in range.
    pub fn node(&self, idx: usize) -> &RawNode {
        &self.nodes[idx]
    }

    /// Number of materialized nodes.
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    /// True when the tree holds no nodes (unreachable for a parsed tree —
    /// the guard requires a root element; provided for API completeness).
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// Top-level node indices in document order (prolog items, the root
    /// element, epilog items).
    pub fn top_level(&self) -> &[usize] {
        &self.top
    }

    /// Arena index of the root element.
    pub fn root_index(&self) -> usize {
        self.root
    }

    /// The root element node.
    pub fn root(&self) -> &RawNode {
        &self.nodes[self.root]
    }

    /// The root element's namespace declarations (`xmlns`, `xmlns:*`),
    /// verbatim and in document order — IO-REQ-25's "root namespace
    /// declarations captured verbatim" (the dirty-part writer re-emits
    /// these on the root and may only use prefixes declared here,
    /// IO-REQ-7).
    pub fn root_ns_decls(&self) -> Vec<&RawAttr> {
        match &self.nodes[self.root].kind {
            RawKind::Element { attrs, .. } => attrs
                .iter()
                .filter(|a| a.name == b"xmlns" || a.name.starts_with(b"xmlns:"))
                .collect(),
            // The root index always points at an element by construction.
            _ => Vec::new(),
        }
    }

    /// What the SEC-REQ-2 guard observed on its clean scan.
    pub fn guard_report(&self) -> &GuardReport {
        &self.report
    }
}

/// Positions come from an in-memory slice, so they always fit `usize`;
/// the saturation is unreachable and exists to keep this total without a
/// panic path (IO-REQ-15).
fn clamp_pos(pos: u64) -> usize {
    usize::try_from(pos).unwrap_or(usize::MAX)
}

/// Collect attributes verbatim (document order, raw values). Attribute
/// syntax breakage (duplicates, missing quotes) is a typed parse error.
fn read_attrs(tag: &BytesStart<'_>, offset: usize) -> Result<Vec<RawAttr>, XmlError> {
    let mut attrs = Vec::new();
    for attr in tag.attributes() {
        let attr = attr.map_err(|e| XmlError::Parse {
            offset,
            detail: e.to_string(),
        })?;
        attrs.push(RawAttr {
            name: attr.key.as_ref().to_vec(),
            value_raw: attr.value.into_owned(),
        });
    }
    Ok(attrs)
}

/// Append a node, attach it to the open element (or the top level), and
/// enforce the DM-REQ-19 ceiling on materialized nodes.
fn push_node(
    nodes: &mut Vec<RawNode>,
    top: &mut Vec<usize>,
    stack: &[usize],
    node: RawNode,
    limits: &XmlLimits,
    offset: usize,
) -> Result<usize, XmlError> {
    let idx = nodes.len();
    if idx as u64 >= limits.max_nodes {
        return Err(XmlError::Guard(GuardViolation::NodeCeiling { offset }));
    }
    nodes.push(node);
    match stack.last() {
        Some(&parent) => {
            if let Some(RawNode {
                kind: RawKind::Element { children, .. },
                ..
            }) = nodes.get_mut(parent)
            {
                children.push(idx);
            }
        }
        None => top.push(idx),
    }
    Ok(idx)
}

/// [`push_node`] for leaf kinds (span is the whole content).
fn push_leaf(
    nodes: &mut Vec<RawNode>,
    top: &mut Vec<usize>,
    stack: &[usize],
    span: Span,
    kind: RawKind,
    limits: &XmlLimits,
) -> Result<usize, XmlError> {
    let offset = span.start;
    push_node(nodes, top, stack, RawNode { span, kind }, limits, offset)
}
