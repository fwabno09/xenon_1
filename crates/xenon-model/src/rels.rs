//! IO-A1 relationship-graph validation (SPEC-03 §4.1 + the expanded rel
//! edge table).
//!
//! Inputs are *parsed* rels parts — package `.rels` and per-part rels —
//! which is why this graph lives in xenon-model: the ARCH-REQ-1
//! provisional edge set gives xenon-opc no XML knowledge (layer_check.rs;
//! PROGRESS placement finding 2026-07-27). Steps, per the spec: edge list
//! in file order per rels part (INV-4); duplicate `Id` keeps both edges
//! with a `duplicate-rel-id` diagnostic and first-wins navigation; each
//! internal target classified resolvable / dangling / self-loop /
//! cross-part cycle (cycles are legal in OPC — recorded, no diagnostic);
//! exactly one package-level officeDocument edge (zero fatal, enforced by
//! the caller; multiple first-in-file-order + `invalid-structure`);
//! external targets recorded verbatim, never dereferenced (SEC-REQ-4).
//! Postcondition: graph navigable, every anomaly diagnosed or fatal.
//! Complexity O(E) (the cycle pass is one Tarjan SCC run, O(V+E)).
//!
//! [`append_relationship`] is this module's first WRITE path (as of
//! `xenon_model::edit::add_slide_and_reserialize`): every function above
//! it only ever reads an already-parsed rels part (either the validated
//! [`RelGraph`], or [`parse_rels_tree`]'s own raw, unresolved rows —
//! `add_slide_and_reserialize` reuses the latter directly to scan an
//! existing rels part's own `Relationship@Id` values and to read a real
//! `slideLayout` relationship's own `Type`/`Target` verbatim, rather than
//! duplicating a second rels-row parser just for its own write path).
//! [`SLIDE_RELATIONSHIP_TYPE`] joins [`OFFICE_DOCUMENT_TYPE`]/
//! [`OFFICE_DOCUMENT_TYPE_STRICT`] as this module's third fixed
//! relationship-type-URI constant.
//!
//! [`append_relationship_external`]/[`remove_relationship`] are this
//! module's second write path (as of
//! `xenon_model::edit::set_run_hyperlink_and_reserialize`, a run's own
//! `a:rPr/a:hlinkClick`): the first call site that needs
//! `TargetMode="External"` at all — [`append_relationship`]'s own doc
//! comment states why that stayed a fixed, Internal-only default rather
//! than growing a parameter no caller needed yet — and this module's
//! first DELETE, needed since a caller may replace or remove a hyperlink
//! outright (unlike `add_slide_and_reserialize`'s own append-only need).

use std::collections::BTreeMap;

use crate::diag::{Diagnostic, InvalidValueHandling};
use xenon_xml::rawtree::{RawAttr, RawKind, RawTree};

/// The package-level rels source (`/_rels/.rels` edges hang off the
/// package itself, not a part).
pub const PACKAGE_SOURCE: &str = "/";

/// Transitional officeDocument relationship type (ECMA-376). IO-A1 step 4
/// keys on this URI.
pub const OFFICE_DOCUMENT_TYPE: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument";
/// ISO Strict spelling, accepted per IO-REQ-19 (Strict decks open; the
/// per-part variant *recording* of IO-REQ-14 is still to land).
pub const OFFICE_DOCUMENT_TYPE_STRICT: &str =
    "http://purl.oclc.org/ooxml/officeDocument/relationships/officeDocument";
/// Transitional `slide` relationship type (ECMA-376) — the `Type` URI a
/// `presentation.xml.rels` row uses to reference a slide part
/// (`xenon_model::edit::add_slide_and_reserialize`'s own new
/// `Relationship`; confirmed against every real `corpus/00_smoke/*.pptx`
/// fixture's own `ppt/_rels/presentation.xml.rels` before writing this
/// constant, not guessed). Transitional only, unlike
/// [`OFFICE_DOCUMENT_TYPE`]/[`OFFICE_DOCUMENT_TYPE_STRICT`]'s own pair: the
/// one write call site always targets a fresh `Relationship` row on a
/// package this same primitive already read as Transitional-shaped
/// elsewhere (this constant is never used to *match* an existing row, only
/// to *author* a new one, so there is no Strict-input case to accept here
/// the way [`OFFICE_DOCUMENT_TYPE_STRICT`]'s own read-side matching needs).
pub const SLIDE_RELATIONSHIP_TYPE: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide";

/// `…/relationships/image` — the type a part uses to reach a media part
/// in `/ppt/media`.
///
/// Same `officeDocument/2006` family as [`SLIDE_RELATIONSHIP_TYPE`]; see
/// that constant's own doc comment for the provenance note that applies
/// to every URI in this module.
pub const IMAGE_RELATIONSHIP_TYPE: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/image";
/// Transitional `hyperlink` relationship type (ECMA-376) — the `Type` URI
/// [`append_relationship_external`]'s own one real call site
/// (`xenon_model::edit::set_run_hyperlink_and_reserialize`) always writes
/// for a run's own `a:rPr/a:hlinkClick@r:id` relationship. Unlike
/// [`SLIDE_RELATIONSHIP_TYPE`]'s own doc comment, **not** confirmed against
/// a real `corpus/00_smoke/*.pptx` fixture — none of this repo's own
/// checked-in fixtures happens to author a real hyperlink — stated here
/// honestly rather than claiming a verification that did not happen; this
/// is the plain, well-known ECMA-376 URI (the transitional
/// `relationships/hyperlink` leaf every other Transitional relationship
/// type in this module already shares as its own path prefix).
pub const HYPERLINK_RELATIONSHIP_TYPE: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink";
/// Transitional `vmlDrawing` relationship type (ECMA-376) — the `Type` URI
/// a slide's (or, identically, a worksheet's/document's) own rels part
/// uses to link the pre-OOXML legacy VML compatibility drawing part real
/// PowerPoint still writes alongside an OLE/embedded-object graphic
/// frame's own opaque `p:oleObj` payload. Confirmed against every one of
/// `Test_Examples/pptx/poi_45541_Footer.pptx`/`poi_45541_Header.pptx`/
/// `poi_45545_Comment.pptx`'s own `ppt/slides/_rels/slide1.xml.rels`
/// (each authors exactly one `Relationship` row of this `Type`, targeting
/// `../drawings/vmlDrawing1.vml`) — read-side only so far
/// (`xenon_core::image::resolve_slide_ole_preview_images`'s own lookup);
/// no write call site authors this relationship type.
pub const VML_DRAWING_RELATIONSHIP_TYPE: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/vmlDrawing";

/// `TargetMode` of an edge (SPEC-03 RelEdge.mode).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RelMode {
    /// Target is a package part (the default when no TargetMode).
    Internal,
    /// Target is outside the package: URI recorded verbatim, never
    /// fetched (SEC-REQ-4).
    External,
}

/// IO-A1 step-3 classification of one edge's target.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetClass {
    /// Internal, resolves to an existing part, no cycle involvement.
    Resolvable,
    /// Internal, resolves, and source/target sit on a cross-part cycle —
    /// legal in OPC; recorded, no diagnostic; navigation stays
    /// demand-driven with a visited set.
    CycleMember,
    /// Internal but the target part is absent or the target string does
    /// not resolve to a part name: navigational nil, `broken-reference`
    /// diagnostic, edge round-trips (IO-REQ-3).
    Dangling,
    /// Internal and resolves to the source part itself: navigational nil
    /// + diagnostic; preserved (IO-A1 edge row).
    SelfLoop,
    /// External mode: never resolved, never fetched.
    External,
}

/// One relationship edge (SPEC-03 RelEdge: {source, id, type_uri, target,
/// mode} plus this reader's resolution facts).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelEdge {
    /// Source part name (lookup form), or [`PACKAGE_SOURCE`] for the
    /// package rels part.
    pub source: String,
    /// `Id` attribute, verbatim.
    pub id: String,
    /// `Type` attribute, verbatim.
    pub type_uri: String,
    /// `Target` attribute, verbatim — fragments/queries and %-sequences
    /// included, never decoded (IO-REQ-12 posture).
    pub target_raw: String,
    /// Internal or External.
    pub mode: RelMode,
    /// The normalized target part name (navigation's part-name prefix:
    /// fragment/query stripped, dot-segments resolved against the source
    /// base). `None` for external or unresolvable targets.
    pub resolved: Option<String>,
    /// IO-A1 step-3 classification.
    pub class: TargetClass,
}

impl RelEdge {
    /// The target part name navigation may follow: `Some` for resolvable
    /// and cycle-member edges (cycles are data), `None` for dangling,
    /// self-loop ("navigational nil"), and external edges.
    pub fn navigable_target(&self) -> Option<&str> {
        match self.class {
            TargetClass::Resolvable | TargetClass::CycleMember => self.resolved.as_deref(),
            TargetClass::Dangling | TargetClass::SelfLoop | TargetClass::External => None,
        }
    }
}

/// The validated relationship graph: every edge of every rels part, in
/// rels-part member order then file order (IO-INV-4/5 determinism).
#[derive(Debug, Clone, Default)]
pub struct RelGraph {
    edges: Vec<RelEdge>,
    /// Index of the navigational officeDocument edge (IO-A1 step 4's
    /// winner). Set by `Package::open`, which enforces the zero => fatal
    /// rule before handing the graph out.
    pub(crate) office_document: Option<usize>,
}

impl RelGraph {
    /// Every edge, in rels-part member order then file order.
    pub fn edges(&self) -> &[RelEdge] {
        &self.edges
    }

    /// Edges whose source is `source`, file order preserved.
    pub fn edges_from(&self, source: &str) -> Vec<&RelEdge> {
        self.edges.iter().filter(|e| e.source == source).collect()
    }

    /// First edge with this (source, id) — IO-A1 step 2's documented
    /// tie-break: duplicate ids resolve to the first occurrence.
    pub fn edge(&self, source: &str, id: &str) -> Option<&RelEdge> {
        self.edges.iter().find(|e| e.source == source && e.id == id)
    }

    /// The navigational package-level officeDocument edge (IO-A1 step 4).
    /// Always `Some` on a successfully opened package — zero edges is the
    /// fatal `E_MALFORMED_REQUIRED` class, enforced at open.
    pub fn office_document(&self) -> Option<&RelEdge> {
        self.office_document.and_then(|i| self.edges.get(i))
    }
}

/// One rels row as parsed, before resolution (file order).
#[derive(Debug, Clone)]
pub(crate) struct RawRel {
    pub source: String,
    pub id: String,
    pub type_uri: String,
    pub target_raw: String,
    pub mode: RelMode,
}

/// Parse one rels part's tree into raw rows, file order (IO-A1 step 1).
/// Tolerant walk: rows missing Id/Type/Target or with non-UTF-8 values
/// are skipped with an `invalid-value` diagnostic (IO-REQ-15 posture —
/// the part's bytes round-trip regardless).
pub(crate) fn parse_rels_tree(
    tree: &RawTree,
    source: &str,
    diags: &mut Vec<Diagnostic>,
) -> Vec<RawRel> {
    let mut rows = Vec::new();
    let children: &[usize] = match &tree.root().kind {
        RawKind::Element { children, .. } => children,
        // Unreachable: RawTree's root is an element by construction.
        _ => return rows,
    };
    for &child in children {
        let (name, attrs) = match &tree.node(child).kind {
            RawKind::Element { name, attrs, .. } => (name, attrs),
            _ => continue,
        };
        if local_name(name) != b"Relationship" {
            continue;
        }
        let id = attr_utf8(attrs, b"Id");
        let type_uri = attr_utf8(attrs, b"Type");
        let target_raw = attr_utf8(attrs, b"Target");
        let (id, type_uri, target_raw) = match (id, type_uri, target_raw) {
            (Some(i), Some(t), Some(g)) => (i, t, g),
            // `attr` names the first missing/undecodable required
            // attribute in OPC declaration order (unprefixed — the
            // relationships vocabulary is authored in the default
            // namespace); `raw: ""` because `attr_utf8`'s `None` covers
            // absent and non-UTF-8 alike. `part` is the *source* part
            // whose rels stream carries the row, the same subject-not-
            // carrier convention `Diagnostic::BrokenReference::source`
            // already uses.
            (id, type_uri, _) => {
                diags.push(Diagnostic::InvalidValue {
                    part: source.to_string(),
                    attr: if id.is_none() {
                        "Relationship/@Id".to_string()
                    } else if type_uri.is_none() {
                        "Relationship/@Type".to_string()
                    } else {
                        "Relationship/@Target".to_string()
                    },
                    raw: String::new(),
                    handling: InvalidValueHandling::ElementSkipped,
                    clamped_to: None,
                    detail: format!("rels row missing Id/Type/Target in {source} rels"),
                });
                continue;
            }
        };
        let mode = match attr_utf8(attrs, b"TargetMode").as_deref() {
            None | Some("Internal") => RelMode::Internal,
            Some("External") => RelMode::External,
            Some(other) => {
                diags.push(Diagnostic::InvalidValue {
                    part: source.to_string(),
                    attr: "Relationship/@TargetMode".to_string(),
                    raw: other.to_string(),
                    handling: InvalidValueHandling::AttributeIgnoredDefaultUsed,
                    clamped_to: None,
                    detail: format!("unknown TargetMode \"{other}\" treated as Internal"),
                });
                RelMode::Internal
            }
        };
        rows.push(RawRel {
            source: source.to_string(),
            id,
            type_uri,
            target_raw,
            mode,
        });
    }
    rows
}

/// Build the validated graph from parsed rows (IO-A1 steps 2–5).
///
/// `part_names` is the byte-exact set of existing part names (lookup
/// form). Returns the graph (its `office_document` unset) plus the indices
/// of every package-level officeDocument edge in file order — the caller
/// owns step 4's zero/multiple decisions because zero is fatal at package
/// level.
pub(crate) fn build_graph(
    rows: Vec<RawRel>,
    part_names: &[String],
    diags: &mut Vec<Diagnostic>,
) -> (RelGraph, Vec<usize>) {
    // Step 2: duplicate ids within one rels part — keep both, diagnose.
    // Determinism note: BTreeMap keys are only a membership device; every
    // ordering that reaches output derives from `rows` order.
    let mut seen: BTreeMap<(&str, &str), u32> = BTreeMap::new();
    for row in &rows {
        let n = seen
            .entry((row.source.as_str(), row.id.as_str()))
            .or_insert(0);
        *n += 1;
        if *n == 2 {
            diags.push(Diagnostic::DuplicateRelId {
                source: row.source.clone(),
                id: row.id.clone(),
            });
        }
    }

    // Step 3 part 1: resolve internal targets against the source base.
    let name_set: Vec<&str> = part_names.iter().map(String::as_str).collect();
    let mut resolved: Vec<Option<String>> = Vec::with_capacity(rows.len());
    for row in &rows {
        let r = match row.mode {
            RelMode::External => None,
            RelMode::Internal => resolve_target(&row.source, &row.target_raw)
                .filter(|name| name_set.contains(&name.as_str())),
        };
        resolved.push(r);
    }

    // Step 3 part 2: cross-part cycle detection — one SCC pass over the
    // internal resolvable edges (deterministic: node ids assigned in edge
    // order; no hashed structure anywhere near output order).
    let scc = cycle_components(&rows, &resolved);

    let mut edges = Vec::with_capacity(rows.len());
    for (i, row) in rows.into_iter().enumerate() {
        let (class, resolved_name) = match row.mode {
            RelMode::External => (TargetClass::External, None),
            RelMode::Internal => match resolved.get(i).cloned().flatten() {
                None => {
                    diags.push(Diagnostic::BrokenReference {
                        source: row.source.clone(),
                        id: row.id.clone(),
                        target: row.target_raw.clone(),
                    });
                    (TargetClass::Dangling, None)
                }
                Some(name) if name == row.source => {
                    diags.push(Diagnostic::SelfReference {
                        source: row.source.clone(),
                        id: row.id.clone(),
                    });
                    (TargetClass::SelfLoop, Some(name))
                }
                Some(name) => {
                    if scc.same_nontrivial_component(&row.source, &name) {
                        (TargetClass::CycleMember, Some(name))
                    } else {
                        (TargetClass::Resolvable, Some(name))
                    }
                }
            },
        };
        edges.push(RelEdge {
            source: row.source,
            id: row.id,
            type_uri: row.type_uri,
            target_raw: row.target_raw,
            mode: row.mode,
            resolved: resolved_name,
            class,
        });
    }

    // Step 4 inputs: package-level officeDocument edges in file order.
    let od: Vec<usize> = edges
        .iter()
        .enumerate()
        .filter(|(_, e)| {
            e.source == PACKAGE_SOURCE
                && (e.type_uri == OFFICE_DOCUMENT_TYPE || e.type_uri == OFFICE_DOCUMENT_TYPE_STRICT)
        })
        .map(|(i, _)| i)
        .collect();

    (
        RelGraph {
            edges,
            office_document: None,
        },
        od,
    )
}

/// Resolve a target string to a part name: strip the fragment/query
/// ("navigation uses the part-name prefix only"), join relative targets
/// to the source part's base directory, collapse `.`/`..` segments.
/// `None` when the result escapes the package root or is empty —
/// %-sequences are never decoded (aliasing attacks, A-class).
pub(crate) fn resolve_target(source: &str, target: &str) -> Option<String> {
    let nav = target.split(['#', '?']).next().unwrap_or("");
    if nav.is_empty() {
        return None;
    }
    let joined = if nav.starts_with('/') {
        nav.to_string()
    } else {
        let base = source.rsplit_once('/').map(|(d, _)| d).unwrap_or("");
        format!("{base}/{nav}")
    };
    let mut segments: Vec<&str> = Vec::new();
    for seg in joined.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                // Escaping above the package root is unresolvable.
                segments.pop()?;
            }
            s => segments.push(s),
        }
    }
    if segments.is_empty() {
        return None;
    }
    Some(format!("/{}", segments.join("/")))
}

/// Strongly connected components over the internal resolvable edges.
struct CycleComponents {
    /// Node name -> component id; only nodes on some internal edge appear.
    component: BTreeMap<String, u32>,
    /// Component id -> node count.
    sizes: Vec<u32>,
}

impl CycleComponents {
    /// True when both names sit in the same component of size > 1 — the
    /// cross-part-cycle condition (self-loops are classified separately).
    fn same_nontrivial_component(&self, a: &str, b: &str) -> bool {
        match (self.component.get(a), self.component.get(b)) {
            (Some(&ca), Some(&cb)) => {
                ca == cb
                    && usize::try_from(ca)
                        .ok()
                        .and_then(|i| self.sizes.get(i))
                        .is_some_and(|&n| n > 1)
            }
            _ => false,
        }
    }
}

/// Iterative Tarjan SCC (no recursion: hostile graphs must not overflow
/// the stack, IO-REQ-15). Node ids are assigned in edge order, so the
/// result is deterministic for a given package.
fn cycle_components(rows: &[RawRel], resolved: &[Option<String>]) -> CycleComponents {
    let mut ids: BTreeMap<String, usize> = BTreeMap::new();
    let mut names: Vec<String> = Vec::new();
    let mut adj: Vec<Vec<usize>> = Vec::new();
    let mut intern = |name: &str, names: &mut Vec<String>, adj: &mut Vec<Vec<usize>>| -> usize {
        if let Some(&i) = ids.get(name) {
            return i;
        }
        let i = names.len();
        ids.insert(name.to_string(), i);
        names.push(name.to_string());
        adj.push(Vec::new());
        i
    };
    for (row, res) in rows.iter().zip(resolved.iter()) {
        if let Some(target) = res {
            if row.mode == RelMode::Internal && target != &row.source {
                let s = intern(&row.source, &mut names, &mut adj);
                let t = intern(target, &mut names, &mut adj);
                adj[s].push(t);
            }
        }
    }

    let n = names.len();
    let mut index: Vec<Option<u32>> = vec![None; n];
    let mut low: Vec<u32> = vec![0; n];
    let mut on_stack: Vec<bool> = vec![false; n];
    let mut stack: Vec<usize> = Vec::new();
    let mut component: Vec<Option<u32>> = vec![None; n];
    let mut sizes: Vec<u32> = Vec::new();
    let mut next_index: u32 = 0;

    for start in 0..n {
        if index[start].is_some() {
            continue;
        }
        // Explicit DFS frames: (node, next child position).
        let mut frames: Vec<(usize, usize)> = vec![(start, 0)];
        while let Some(&mut (v, ref mut ci)) = frames.last_mut() {
            if *ci == 0 {
                index[v] = Some(next_index);
                low[v] = next_index;
                next_index = next_index.saturating_add(1);
                stack.push(v);
                on_stack[v] = true;
            }
            if let Some(&w) = adj[v].get(*ci) {
                *ci += 1;
                match index[w] {
                    None => frames.push((w, 0)),
                    Some(wi) => {
                        if on_stack[w] {
                            low[v] = low[v].min(wi);
                        }
                    }
                }
            } else {
                // v is finished: root check, then pop the frame.
                if Some(low[v]) == index[v] {
                    let comp = u32::try_from(sizes.len()).unwrap_or(u32::MAX);
                    let mut count: u32 = 0;
                    while let Some(w) = stack.pop() {
                        on_stack[w] = false;
                        component[w] = Some(comp);
                        count += 1;
                        if w == v {
                            break;
                        }
                    }
                    sizes.push(count);
                }
                frames.pop();
                if let Some(&mut (u, _)) = frames.last_mut() {
                    low[u] = low[u].min(low[v]);
                }
            }
        }
    }

    let mut by_name: BTreeMap<String, u32> = BTreeMap::new();
    for (i, name) in names.into_iter().enumerate() {
        if let Some(c) = component[i] {
            by_name.insert(name, c);
        }
    }
    CycleComponents {
        component: by_name,
        sizes,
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
fn attr_utf8(attrs: &[RawAttr], name: &[u8]) -> Option<String> {
    attrs
        .iter()
        .find(|a| a.name == name)
        .and_then(|a| String::from_utf8(a.value_raw.clone()).ok())
}

// ------------------------------------------------------------ write path

/// Append one new `<Relationship Id="…" Type="…" Target="…"/>` (always
/// `TargetMode` `Internal` — the implicit default when the attribute is
/// omitted, IO-A1's own [`RelMode::Internal`] rule; no real call site in
/// this crate ever needs to author an External one, so there is no
/// parameter for it yet) as the new LAST child of a rels part's own root
/// `Relationships` element — this module's own doc comment above states
/// why this exists at all (`xenon_model::edit::add_slide_and_reserialize`'s
/// own new `presentation.xml.rels` row). Same pure-splice technique as
/// [`crate::content_types::append_override`] (independently duplicated,
/// not shared — see that function's own doc comment for why).
///
/// `id`/`type_uri`/`target` are written verbatim between double quotes,
/// UNESCAPED — see [`crate::content_types::append_override`]'s own doc
/// comment for the identical reasoning: every real call site passes only
/// a digit-built `rIdN` id, one of this module's own fixed relationship-
/// type constants, or bytes copied verbatim from an already-valid,
/// already-escaped `Target`/`Type` attribute this crate itself just parsed
/// out of a real rels part via [`parse_rels_tree`] (`RawRel::target_raw`/
/// `RawRel::type_uri` are *raw, unexpanded* values per that function's own
/// doc comment — i.e. already in escaped form, safe to re-embed verbatim
/// with no decode/re-encode round trip) — never genuinely arbitrary
/// caller-supplied free text.
///
/// Prefixed with `"\n  "` (newline + 2-space indent) before splicing —
/// cosmetic only (element WHITESPACE is never significant to an XML
/// parser, so an unindented insert would already be equally well-formed
/// and equally correct), matching every real `corpus/00_smoke/*.pptx`
/// fixture's own one-`Relationship`-per-line, 2-space-indented style, so
/// a human opening the edited file's rels part in a text editor sees a
/// normally-formatted row, not one crammed onto the closing tag's own
/// line.
pub fn append_relationship(tree: &RawTree, id: &str, type_uri: &str, target: &str) -> Vec<u8> {
    let elem = format!("\n  <Relationship Id=\"{id}\" Type=\"{type_uri}\" Target=\"{target}\"/>");
    append_last_child(tree, tree.root_index(), elem.as_bytes())
}

/// [`append_relationship`]'s own External-`TargetMode` sibling —
/// `xenon_model::edit::set_run_hyperlink_and_reserialize`'s own hyperlink
/// relationship is the first write call site in this crate that needs
/// `TargetMode="External"` at all ([`append_relationship`]'s own doc
/// comment: "no real call site… needs to author an External one, so there
/// is no parameter for it yet") — added as a separate function rather than
/// a parameter on that one so its own existing, single call site and doc
/// comment stay completely unchanged; both funnel through the identical
/// [`append_last_child`] splice, same "\n  " cosmetic-indent convention.
///
/// **Unlike [`append_relationship`], `target` here is escaped**
/// ([`escape_attr_value`]): that function's own "written verbatim,
/// unescaped" contract is safe only because every one of ITS real call
/// sites passes a digit-built id, a fixed type constant, or bytes already
/// copied verbatim from an already-escaped source attribute — never
/// genuinely open text. This function's own `target` is a hyperlink URL a
/// caller supplied directly (`set_run_hyperlink_and_reserialize`'s own
/// `url` parameter) — genuinely open, and could contain `&`/`<`/`>`/`"`,
/// any of which would otherwise corrupt the surrounding XML outright.
/// `id`/`type_uri` are escaped too, defense in depth (in practice always a
/// mint-generated `rId{N}` / one of this module's own fixed constants,
/// neither of which needs it).
pub fn append_relationship_external(
    tree: &RawTree,
    id: &str,
    type_uri: &str,
    target: &str,
) -> Vec<u8> {
    let elem = format!(
        "\n  <Relationship Id=\"{}\" Type=\"{}\" Target=\"{}\" TargetMode=\"External\"/>",
        escape_attr_value(id),
        escape_attr_value(type_uri),
        escape_attr_value(target),
    );
    append_last_child(tree, tree.root_index(), elem.as_bytes())
}

/// Escapes `&`/`<`/`>`/`"` for safe placement inside a double-quoted XML
/// attribute value — needed by [`append_relationship_external`] alone (see
/// that function's own doc comment for why [`append_relationship`] never
/// needed this). No existing helper in this crate is reusable here
/// (`xenon_model::emit`'s own `escape_attr_value` is private to that
/// module, and SPEC-02's layering gives this module no dependency on it
/// besides — confirmed by reading before writing this, not assumed), so
/// this is a small, independently-duplicated copy — the same "one small
/// duplicated definition, safer than coupling two modules for it" posture
/// this module's own [`append_last_child`] already takes relative to
/// `xenon_model::content_types`'s identical copy.
fn escape_attr_value(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            _ => out.push(c),
        }
    }
    out
}

/// Splice `insert_bytes` in as a new LAST child of the element at
/// `elem_node` — the identical technique (and identical doc-comment
/// reasoning) as `crate::content_types`'s own private copy of this same
/// function; see that module's own copy for the full explanation.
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
        // `insert_bytes`' own leading `"\n  "` (see `append_relationship`'s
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

/// Remove the `<Relationship>` row with this `Id` from a rels part's own
/// root `Relationships` element — the deletion counterpart of
/// [`append_relationship`]/[`append_relationship_external`], needed by
/// `xenon_model::edit::set_run_hyperlink_and_reserialize`'s own `url:
/// None` path (drop the now-unreferenced relationship a removed
/// `a:hlinkClick` pointed at) and its `url: Some(...)` REPLACE path (drop
/// the PRIOR relationship before minting and appending a fresh one — that
/// primitive's own doc comment states the exact reasoning for pruning in
/// both cases alike). A pure byte-range excision of the matched
/// `<Relationship …/>` element's own span: every other byte, including
/// whatever whitespace immediately precedes/follows it, is left exactly
/// as authored. **Honest limitation**: unlike [`append_last_child`]'s own
/// whitespace-relocation care on the append side, this function makes no
/// attempt to also remove the row's own leading `"\n  "` indent —
/// cosmetic only (insignificant whitespace inside an element's content is
/// always legal XML, never a validity or semantic concern), not attempted
/// here since a deletion (unlike an append) has no "new content" of its
/// own to carry that whitespace forward on.
///
/// A no-op (returns `tree.src()`, byte-identical) when no `Relationship`
/// with this `Id` exists at all — expected, not an error, whenever a
/// hlinkClick's own `@r:id` never actually resolved to a real relationship
/// row in the first place (a pre-existing authoring inconsistency this
/// primitive did not create and has no obligation to fix).
///
/// `Id`/element-name matching is plain, namespace-oblivious attribute/
/// local-name text comparison — the same posture this module's own
/// [`parse_rels_tree`]/[`local_name`] already take for this exact file
/// format (real `.rels` parts never prefix `Relationship`/`Id` with a
/// namespace prefix at all — [`parse_rels_tree`]'s own reader already
/// relies on this, via [`attr_utf8`]'s own plain, unprefixed name match).
pub fn remove_relationship(tree: &RawTree, id: &str) -> Vec<u8> {
    let src = tree.src();
    let root = tree.root_index();
    let RawKind::Element { children, .. } = &tree.node(root).kind else {
        return src.to_vec();
    };
    let target = children.iter().copied().find(|&c| {
        let RawKind::Element { name, attrs, .. } = &tree.node(c).kind else {
            return false;
        };
        local_name(name) == b"Relationship"
            && attrs
                .iter()
                .any(|a| local_name(&a.name) == b"Id" && a.value_raw == id.as_bytes())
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
