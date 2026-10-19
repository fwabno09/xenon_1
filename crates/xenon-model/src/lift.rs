//! The P0 per-part lift (SPEC-01 §5 DM-A1, App K B.3 read-subset rows,
//! B.5 capture discipline; plan W3–4).
//!
//! `lift_part` walks one parsed part looking for the shape-bearing spine
//! `root → p:cSld → p:spTree`; parts without it are simply not
//! shape-bearing (`Ok(None)`, no diagnostics). Every element the lift
//! types is captured through [`capture_children`], so all unmodeled
//! content lands in per-element `UnknownBag`s with B.47 anchors and the
//! capture+emit identity holds at every typed level (the suite headline).
//!
//! **Trial-lift rule (zero-silent-loss):** an element is typed only when
//! the lift can own it without dropping bytes. Candidates that fail their
//! trial — a shape without a parseable `cNvPr@id`, a run whose `a:t` has
//! structured children, an `a:xfrm` whose typed attributes do not parse —
//! stay in their parent's bag byte-verbatim, with an `invalid-value`
//! diagnostic where the failure is an anomaly. Out-of-subset kinds
//! (foreign-namespace elements) capture silently: not anomalies, just
//! not-yet-modeled (DM-REQ-8 — subset membership changes what can be said,
//! never whether content survives). `p:cxnSp` **joined the typed subset**
//! as [`crate::tree::ShapeNode::Connector`] (built by [`build_cxn`],
//! reusing [`crate::tree::Shape`] itself — see that variant's own doc
//! comment for why); `p:graphicFrame` **joined next** as
//! [`crate::tree::ShapeNode::GraphicFrame`] (built by
//! [`build_graphic_frame`], its own dedicated struct — internals
//! (`a:graphic` in full) stay bag-preserved, only identity/placeholder-
//! link/own-`p:xfrm`/graphic-`uri` are typed).
//!
//! **Namespaces:** element and attribute names resolve through the
//! in-scope `xmlns` bindings (prefixes are never trusted); both the ECMA
//! Transitional and ISO Strict URI families are accepted (IO-REQ-19 read
//! posture — per-part variant *recording* is still to land, same status
//! as the rels layer). URIs compare over raw bytes (an `xmlns` value
//! spelled with character references would not match — pathological, and
//! such elements safely degrade to unknown).
//!
//! **Ceilings (DM-REQ-19):** the per-part lifted-element ceiling (2^22)
//! is subsumed by the parse-side node ceiling (`XmlLimits::max_nodes`,
//! bound twice in xenon-xml) since lifted elements ⊆ parsed nodes. The
//! per-object UnknownBag ceiling (2^16) binds here: a breach stops the
//! part's lift entirely — bytes stay authoritative and opaque, one
//! `resource-limit` diagnostic, no partial model. The group-DFS depth
//! bound (256; SPEC-01 §11 edge row) makes deeper subtrees opaque with an
//! `invalid-structure` diagnostic; lift recursion is therefore bounded
//! regardless of guard configuration. **SPEC-14's "shapes per slide" row**
//! (Ceiling quick-reference table, default 100,000, error-detail key
//! `max_shapes`) binds in [`shape_liftable`] via [`MAX_SHAPES_PER_SLIDE`]:
//! this ceiling counts every shape *candidate* [`shape_liftable`] accepts
//! across the whole part's shape tree (top level plus every nested
//! `p:grpSp`, the same DFS the depth bound already walks — a slide's
//! total shape cost is not just its top-level count), independently of
//! the unrelated per-object bag ceiling above. Unlike that ceiling's
//! whole-part-opaque breach, this one follows the depth bound's own
//! narrower precedent (SEC-REQ-7 "bound the work, keep the bytes" read
//! literally, not maximally): once the ceiling is reached, every further
//! candidate — at any depth, including ones inside a `p:grpSp` opened
//! after the ceiling — simply stays unmodeled in its parent's
//! `UnknownBag` (byte-verbatim, zero silent loss) instead of being typed;
//! shapes already typed keep their model. Exactly one `resource-limit`
//! diagnostic is pushed on the breach (not one per excess candidate —
//! that would itself be a diagnostics-ceiling-shaped DoS surface, the
//! table's own next row).
//!
//! **Identity (DM-A1):** ids allocate in document order of the `cNvPr`
//! elements; duplicates take `:dup<ordinal>` + `duplicate-id` diagnostic
//! (B.4); post-derivation uniqueness is asserted — a residual collision
//! is a detected fault and fails loud as [`LiftError::Internal`]
//! (`E_INTERNAL` class at the API boundary), never a silent tiebreak
//! (SPEC-01 §19).

use std::collections::{BTreeMap, BTreeSet};

use crate::capture::{capture_children, CapturedChildren};
use crate::diag::{Diagnostic, InvalidValueHandling};
use crate::object_id::ObjectId;
use crate::tree::{
    AlignKind, AnchorKind, Autofit, AutofitKind, BodyPr, Bullet, BulletFont, BulletKind,
    BulletSize, CapsKind, ChildRef, ColorSpec, ColorValue, FillChoice, FillChoiceKind, FontFace,
    GraphicFrame, GraphicRef, GroupShape, HlinkClick, LiftedPart, LiftedPresentation, LnProps,
    NotesMasterIdRef, ParaProps, Paragraph, PctOrPts, PhRef, Picture, PointEl, Run, RunKind,
    RunProps, Shape, ShapeNode, ShapeTree, SizeEl, SizeEmu, SlideIdRef, SlideMasterIdRef, SpPr,
    SpacingSpec, SrcRect, StrikeKind, TabAlignKind, TabList, TabStop, Table, TableCell, TableRow,
    TableRun, TextBody, UnderlineKind, VertKind, WrapKind, Xfrm,
};
use xenon_xml::rawtree::{RawAttr, RawKind, RawTree};
use xenon_xml::text::{attr_value, element_text};

/// Group-DFS depth bound (SPEC-01 §11 edge row): shape candidates nested
/// deeper than this stay opaque in their group's bag.
pub const MAX_GROUP_DEPTH: u32 = 256;

/// SPEC-14 "Ceiling quick-reference" table, "shapes per slide" row
/// (error-detail key `max_shapes`). Total shape *candidates*
/// [`shape_liftable`] accepts across one part's whole shape tree — top
/// level plus every nested group, at any depth. See the module doc
/// comment's "Ceilings" paragraph for the breach behavior (partial
/// degrade: further candidates stay bag-preserved, not a whole-part
/// opaque fallback).
pub const MAX_SHAPES_PER_SLIDE: usize = 100_000;

/// DM-REQ-19: max UnknownBag entries per object (2^16). Breach stops the
/// part's lift; the part's bytes remain authoritative and opaque.
pub const MAX_BAG_ENTRIES_PER_OBJECT: usize = 1 << 16;

/// Fatal lift faults. The only variant is the detected-impossible class
/// (`E_INTERNAL` at the API boundary): a post-derivation ObjectId
/// collision (SPEC-01 §19 — "fail loud, never disambiguate silently").
/// Everything else the lift encounters is a diagnostic, never an error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LiftError {
    /// Detected internal impossibility; the model for this part must not
    /// be used.
    Internal {
        /// Human-readable detail.
        detail: String,
    },
}

impl core::fmt::Display for LiftError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            LiftError::Internal { detail } => write!(f, "E_INTERNAL: {detail}"),
        }
    }
}

impl std::error::Error for LiftError {}

// ------------------------------------------------------------ namespaces

// `pub(crate)`: `package::detect_variant` (IO-REQ-14 per-part variant
// recording) reuses these exact three pairs so the read posture (which
// URIs count as "this part's namespace") and the variant fact (which half
// of the pair matched) can never drift apart — one array per family,
// `[Transitional, Strict]` by construction.
pub(crate) const NS_PML: &[&[u8]] = &[
    b"http://schemas.openxmlformats.org/presentationml/2006/main",
    b"http://purl.oclc.org/ooxml/presentationml/main",
];
pub(crate) const NS_DML: &[&[u8]] = &[
    b"http://schemas.openxmlformats.org/drawingml/2006/main",
    b"http://purl.oclc.org/ooxml/drawingml/main",
];
pub(crate) const NS_REL: &[&[u8]] = &[
    b"http://schemas.openxmlformats.org/officeDocument/2006/relationships",
    b"http://purl.oclc.org/ooxml/officeDocument/relationships",
];

/// Namespace family of a resolved URI (only the families the P0 subset
/// speaks; everything else is unknown by construction).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Family {
    /// PresentationML (`p:` conventionally).
    Pml,
    /// DrawingML main (`a:` conventionally).
    Dml,
    /// officeDocument relationships (`r:` conventionally).
    Rel,
}

fn family_of(uri: &[u8]) -> Option<Family> {
    if NS_PML.contains(&uri) {
        Some(Family::Pml)
    } else if NS_DML.contains(&uri) {
        Some(Family::Dml)
    } else if NS_REL.contains(&uri) {
        Some(Family::Rel)
    } else {
        None
    }
}

/// One `xmlns` scope: bindings introduced by one element, chained to the
/// enclosing scope. Prefix `""` is the default namespace (which applies
/// to unprefixed *element* names only, per XML-NS).
struct Scope {
    parent: usize,
    binds: Vec<(Vec<u8>, Vec<u8>)>,
}

/// Sentinel for "no scope in the chain".
const NO_SCOPE: usize = usize::MAX;

/// Per-element namespace resolution, precomputed once per part with an
/// explicit stack (no recursion on hostile depth — IO-REQ-15 posture).
struct NsIndex {
    /// Node index → innermost scope index (`NO_SCOPE` when none).
    scope_of: Vec<usize>,
    scopes: Vec<Scope>,
}

impl NsIndex {
    fn build(tree: &RawTree) -> NsIndex {
        let mut scope_of = vec![NO_SCOPE; tree.len()];
        let mut scopes: Vec<Scope> = Vec::new();
        let mut stack: Vec<(usize, usize)> = vec![(tree.root_index(), NO_SCOPE)];
        while let Some((node, parent_scope)) = stack.pop() {
            let RawKind::Element {
                attrs, children, ..
            } = &tree.node(node).kind
            else {
                continue;
            };
            let mut binds: Vec<(Vec<u8>, Vec<u8>)> = Vec::new();
            for attr in attrs {
                if attr.name == b"xmlns" {
                    binds.push((Vec::new(), attr.value_raw.clone()));
                } else if let Some(prefix) = attr.name.strip_prefix(b"xmlns:") {
                    binds.push((prefix.to_vec(), attr.value_raw.clone()));
                }
            }
            let scope = if binds.is_empty() {
                parent_scope
            } else {
                scopes.push(Scope {
                    parent: parent_scope,
                    binds,
                });
                scopes.len() - 1
            };
            scope_of[node] = scope;
            for &child in children {
                stack.push((child, scope));
            }
        }
        NsIndex { scope_of, scopes }
    }

    /// Resolve a prefix (`b""` = default) in the element's scope chain.
    fn resolve_prefix(&self, element: usize, prefix: &[u8]) -> Option<&[u8]> {
        let mut cursor = self.scope_of.get(element).copied().unwrap_or(NO_SCOPE);
        while cursor != NO_SCOPE {
            let scope = &self.scopes[cursor];
            if let Some((_, uri)) = scope.binds.iter().find(|(p, _)| p == prefix) {
                return Some(uri);
            }
            cursor = scope.parent;
        }
        None
    }

    /// Resolved (family, local name) of an element; `None` when the node
    /// is not an element, its prefix is unbound, or the URI is outside
    /// the families the subset speaks.
    fn elem_name<'t>(&self, tree: &'t RawTree, node: usize) -> Option<(Family, &'t [u8])> {
        let RawKind::Element { name, .. } = &tree.node(node).kind else {
            return None;
        };
        let (prefix, local) = split_qname(name);
        let uri = self.resolve_prefix(node, prefix)?;
        Some((family_of(uri)?, local))
    }

    /// True iff the node is an element in `family` with this local name.
    fn is_elem(&self, tree: &RawTree, node: usize, family: Family, local: &[u8]) -> bool {
        match self.elem_name(tree, node) {
            Some((f, l)) => f == family && l == local,
            None => false,
        }
    }

    /// Resolved (family, local) of a *prefixed* attribute name
    /// (unprefixed attributes have no namespace per XML-NS ⇒ `None`).
    fn attr_family<'a>(&self, element: usize, attr_name: &'a [u8]) -> Option<(Family, &'a [u8])> {
        let (prefix, local) = split_qname(attr_name);
        if prefix.is_empty() {
            return None;
        }
        let uri = self.resolve_prefix(element, prefix)?;
        Some((family_of(uri)?, local))
    }
}

fn split_qname(name: &[u8]) -> (&[u8], &[u8]) {
    match name.iter().position(|&b| b == b':') {
        Some(colon) => (&name[..colon], &name[colon + 1..]),
        None => (&[], name),
    }
}

// --------------------------------------------------------------- context

/// Per-part lift state: identity allocation (DM-A1), ceilings, and the
/// fail-loud channel.
struct Ctx<'a> {
    part: &'a str,
    ns: NsIndex,
    /// `cNvPr@id` → occurrences so far (duplicate detection, B.4).
    dup: BTreeMap<u32, u32>,
    /// Post-derivation uniqueness set (DM-A1 postcondition).
    seen: BTreeSet<ObjectId>,
    /// Set on a detected ObjectId collision (fail loud at the top).
    internal: Option<String>,
    /// Set on a DM-REQ-19 bag-ceiling breach (part goes opaque).
    breach: bool,
    /// Total accepted shape candidates so far, across the whole part's
    /// shape tree (SPEC-14 `max_shapes`; see [`MAX_SHAPES_PER_SLIDE`]).
    shape_count: usize,
    /// Set once the `max_shapes` ceiling has been diagnosed, so exactly
    /// one `resource-limit` diagnostic is pushed regardless of how many
    /// further candidates are seen afterward.
    shapes_breach_diagnosed: bool,
    diags: &'a mut Vec<Diagnostic>,
}

impl Ctx<'_> {
    /// DM-A1 steps 2–4: allocate the id for one authored `cNvPr@id`, in
    /// document order of the `cNvPr` elements.
    fn alloc_id(&mut self, cnvpr_id: u32) -> ObjectId {
        let count = self.dup.entry(cnvpr_id).or_insert(0);
        let id = if *count == 0 {
            ObjectId::derive_shape(self.part, cnvpr_id)
        } else {
            self.diags.push(Diagnostic::DuplicateId {
                part: self.part.to_string(),
                cnvpr_id,
            });
            ObjectId::derive_shape_dup(self.part, cnvpr_id, *count)
        };
        *count += 1;
        if !self.seen.insert(id) && self.internal.is_none() {
            // Astronomically unlikely and *detected*: fail loud, never
            // disambiguate silently (SPEC-01 §19).
            self.internal = Some(format!(
                "ObjectId collision in {} on {}",
                self.part,
                id.to_hex()
            ));
        }
        id
    }

    /// DM-REQ-19 per-object bag ceiling, checked after every capture.
    fn note_bag(&mut self, cap: &CapturedChildren) {
        if cap.bag.len() > MAX_BAG_ENTRIES_PER_OBJECT {
            self.breach = true;
        }
    }

    /// Push one structured `invalid-value` diagnostic (Appendix E's own
    /// detail dictionary -- see `Diagnostic::InvalidValue`'s field docs
    /// for the `attr`/`raw` conventions). `clamped_to` is always `None`
    /// here: no lift-time site clamps (every anomaly this pass absorbs is
    /// an ignore-with-default or a skip, never a bound), so the helper
    /// does not take a parameter no caller could honestly pass.
    fn invalid_value(
        &mut self,
        attr: &str,
        raw: String,
        handling: InvalidValueHandling,
        detail: String,
    ) {
        self.diags.push(Diagnostic::InvalidValue {
            part: self.part.to_string(),
            attr: attr.to_string(),
            raw,
            handling,
            clamped_to: None,
            detail,
        });
    }
}

// ---------------------------------------------------------- small helpers

fn elem_parts(tree: &RawTree, node: usize) -> Option<(&[RawAttr], &[usize])> {
    match &tree.node(node).kind {
        RawKind::Element {
            attrs, children, ..
        } => Some((attrs, children)),
        _ => None,
    }
}

fn find_child(
    tree: &RawTree,
    ns: &NsIndex,
    parent: usize,
    family: Family,
    local: &[u8],
) -> Option<usize> {
    let (_, children) = elem_parts(tree, parent)?;
    children
        .iter()
        .copied()
        .find(|&c| ns.is_elem(tree, c, family, local))
}

fn attr_raw<'t>(attrs: &'t [RawAttr], name: &[u8]) -> Option<&'t RawAttr> {
    attrs.iter().find(|a| a.name == name)
}

/// Best-effort authored text of one attribute, for `invalid-value`
/// diagnostics' `raw` field only (never an IR/round-trip surface): the
/// decoded value when it decodes, the lossy-decoded raw bytes when it
/// does not (the closest honest "escaped" projection available once
/// decoding has already failed), `""` when the attribute is absent
/// entirely (no authored value exists to carry).
fn attr_raw_text(attrs: &[RawAttr], name: &[u8]) -> String {
    attr_raw(attrs, name).map_or_else(String::new, |a| match attr_value(&a.value_raw) {
        Ok(s) => s,
        Err(_) => String::from_utf8_lossy(&a.value_raw).into_owned(),
    })
}

/// Decode one attribute value; outer `None` = absent, inner `None` =
/// present but undecodable (the caller decides whether that fails a
/// trial or earns a diagnostic).
fn attr_decoded(attrs: &[RawAttr], name: &[u8]) -> Option<Option<String>> {
    attr_raw(attrs, name).map(|a| attr_value(&a.value_raw).ok())
}

fn parse_num<T: core::str::FromStr>(attrs: &[RawAttr], name: &[u8]) -> Option<Option<T>> {
    attr_decoded(attrs, name).map(|v| v.and_then(|s| s.parse::<T>().ok()))
}

/// OOXML boolean lexical space: 1/0/true/false.
fn parse_bool(attrs: &[RawAttr], name: &[u8]) -> Option<Option<bool>> {
    attr_decoded(attrs, name).map(|v| {
        v.and_then(|s| match s.as_str() {
            "1" | "true" => Some(true),
            "0" | "false" => Some(false),
            _ => None,
        })
    })
}

/// `@u`'s ECMA `ST_TextUnderlineType` lexical space — see
/// [`crate::tree::UnderlineKind`]'s own doc comment for the "18 vs the
/// spec table's enum(17)" note.
fn underline_kind(s: &str) -> Option<UnderlineKind> {
    Some(match s {
        "none" => UnderlineKind::None,
        "words" => UnderlineKind::Words,
        "sng" => UnderlineKind::Single,
        "dbl" => UnderlineKind::Double,
        "heavy" => UnderlineKind::Heavy,
        "dotted" => UnderlineKind::Dotted,
        "dottedHeavy" => UnderlineKind::DottedHeavy,
        "dash" => UnderlineKind::Dash,
        "dashHeavy" => UnderlineKind::DashHeavy,
        "dashLong" => UnderlineKind::DashLong,
        "dashLongHeavy" => UnderlineKind::DashLongHeavy,
        "dotDash" => UnderlineKind::DotDash,
        "dotDashHeavy" => UnderlineKind::DotDashHeavy,
        "dotDotDash" => UnderlineKind::DotDotDash,
        "dotDotDashHeavy" => UnderlineKind::DotDotDashHeavy,
        "wavy" => UnderlineKind::Wavy,
        "wavyHeavy" => UnderlineKind::WavyHeavy,
        "wavyDbl" => UnderlineKind::WavyDouble,
        _ => return None,
    })
}

/// `@strike`'s ECMA `ST_TextStrikeType` lexical space (3 values).
fn strike_kind(s: &str) -> Option<StrikeKind> {
    Some(match s {
        "noStrike" => StrikeKind::NoStrike,
        "sngStrike" => StrikeKind::SingleStrike,
        "dblStrike" => StrikeKind::DoubleStrike,
        _ => return None,
    })
}

/// `@cap`'s ECMA `ST_TextCapsType` lexical space (3 values).
fn caps_kind(s: &str) -> Option<CapsKind> {
    Some(match s {
        "none" => CapsKind::None,
        "small" => CapsKind::Small,
        "all" => CapsKind::All,
        _ => return None,
    })
}

/// `@algn`'s ECMA `ST_TextAlignType` lexical space (7 named values — see
/// [`crate::tree::AlignKind`]'s own doc comment for the "7 vs the table's
/// own shorter listing" note).
fn align_kind(s: &str) -> Option<AlignKind> {
    Some(match s {
        "l" => AlignKind::Left,
        "ctr" => AlignKind::Center,
        "r" => AlignKind::Right,
        "just" => AlignKind::Justify,
        "justLow" => AlignKind::JustifyLow,
        "dist" => AlignKind::Distribute,
        "thaiDist" => AlignKind::ThaiDistribute,
        _ => return None,
    })
}

/// `@anchor`'s ECMA `ST_TextAnchoringType` lexical space (5 values).
fn anchor_kind(s: &str) -> Option<AnchorKind> {
    Some(match s {
        "t" => AnchorKind::Top,
        "ctr" => AnchorKind::Center,
        "b" => AnchorKind::Bottom,
        "just" => AnchorKind::Justify,
        "dist" => AnchorKind::Distribute,
        _ => return None,
    })
}

/// `@wrap`'s ECMA `ST_TextWrappingType` lexical space (2 values).
fn wrap_kind(s: &str) -> Option<WrapKind> {
    Some(match s {
        "square" => WrapKind::Square,
        "none" => WrapKind::None,
        _ => return None,
    })
}

/// `@vert`'s ECMA `ST_TextVerticalType` lexical space (7 values).
fn vert_kind(s: &str) -> Option<VertKind> {
    Some(match s {
        "horz" => VertKind::Horz,
        "vert" => VertKind::Vert,
        "vert270" => VertKind::Vert270,
        "wordArtVert" => VertKind::WordArtVert,
        "eaVert" => VertKind::EaVert,
        "mongolianVert" => VertKind::MongolianVert,
        "wordArtVertRtl" => VertKind::WordArtVertRtl,
        _ => return None,
    })
}

/// `a:tab@algn`'s ECMA `ST_TextTabAlignType` lexical space (4 values).
fn tab_algn_kind(s: &str) -> Option<TabAlignKind> {
    Some(match s {
        "l" => TabAlignKind::Left,
        "ctr" => TabAlignKind::Center,
        "r" => TabAlignKind::Right,
        "dec" => TabAlignKind::Decimal,
        _ => return None,
    })
}

/// Attributes not consumed by a typed field, recorded order (B.5
/// companion rule: the writer emits typed attrs first, then these,
/// verbatim).
fn residual_attrs(attrs: &[RawAttr], typed: &[&[u8]]) -> Vec<RawAttr> {
    attrs
        .iter()
        .filter(|a| !typed.contains(&a.name.as_slice()))
        .cloned()
        .collect()
}

fn child_ref(ct: &crate::capture::CapturedTyped) -> ChildRef {
    ChildRef {
        ordinal: ct.ordinal,
        node: ct.node,
    }
}

// ---------------------------------------------------------------- mining

/// Mine `cNvPr` out of the (bag-preserved) `p:nv*Pr` child: the authored
/// id and name, plus the `nv*Pr` node for placeholder mining. `None`
/// when the id is missing or unparseable — the candidate then stays in
/// its parent's bag (`Shape.id` is required, SPEC-01 field table).
fn mine_cnvpr(
    tree: &RawTree,
    ctx: &mut Ctx<'_>,
    shape: usize,
    nv_local: &[u8],
) -> Option<(u32, String, usize)> {
    let nv = find_child(tree, &ctx.ns, shape, Family::Pml, nv_local)?;
    let cnvpr = find_child(tree, &ctx.ns, nv, Family::Pml, b"cNvPr")?;
    let (attrs, _) = elem_parts(tree, cnvpr)?;
    let id: u32 = match parse_num::<u32>(attrs, b"id") {
        Some(Some(v)) => v,
        _ => return None,
    };
    let name = match attr_decoded(attrs, b"name") {
        None => String::new(),
        Some(Some(s)) => s,
        Some(None) => {
            ctx.invalid_value(
                "p:cNvPr/@name",
                attr_raw_text(attrs, b"name"),
                InvalidValueHandling::AttributeIgnoredDefaultUsed,
                format!(
                    "{}: cNvPr@name does not decode; modeled as \"\" (bytes preserved)",
                    ctx.part
                ),
            );
            String::new()
        }
    };
    Some((id, name, nv))
}

/// The id-presence half of [`mine_cnvpr`], diagnostic-free (trial use).
fn cnvpr_id_parses(tree: &RawTree, ctx: &Ctx<'_>, shape: usize, nv_local: &[u8]) -> bool {
    let Some(nv) = find_child(tree, &ctx.ns, shape, Family::Pml, nv_local) else {
        return false;
    };
    let Some(cnvpr) = find_child(tree, &ctx.ns, nv, Family::Pml, b"cNvPr") else {
        return false;
    };
    let Some((attrs, _)) = elem_parts(tree, cnvpr) else {
        return false;
    };
    matches!(parse_num::<u32>(attrs, b"id"), Some(Some(_)))
}

/// Mine the placeholder reference from `nv*Pr/p:nvPr/p:ph` (mined copy;
/// the authored bytes stay in the shape's bag).
fn mine_ph(tree: &RawTree, ctx: &mut Ctx<'_>, nv: usize) -> Option<PhRef> {
    let nv_pr = find_child(tree, &ctx.ns, nv, Family::Pml, b"nvPr")?;
    let ph = find_child(tree, &ctx.ns, nv_pr, Family::Pml, b"ph")?;
    let (attrs, _) = elem_parts(tree, ph)?;
    let ph_type = match attr_decoded(attrs, b"type") {
        None => None,
        Some(Some(s)) => Some(s),
        Some(None) => {
            ctx.invalid_value(
                "p:ph/@type",
                attr_raw_text(attrs, b"type"),
                InvalidValueHandling::AttributeIgnoredDefaultUsed,
                format!("{}: p:ph@type does not decode", ctx.part),
            );
            None
        }
    };
    let idx = match parse_num::<u32>(attrs, b"idx") {
        None => None,
        Some(Some(v)) => Some(v),
        Some(None) => {
            ctx.invalid_value(
                "p:ph/@idx",
                attr_raw_text(attrs, b"idx"),
                InvalidValueHandling::AttributeIgnoredDefaultUsed,
                format!("{}: p:ph@idx is not a u32", ctx.part),
            );
            None
        }
    };
    Some(PhRef { ph_type, idx })
}

/// SPEC-01 DM-A2 step 5 (the one step of that post-lift algorithm this
/// per-part lift can actually check right now — see the module docs on
/// why steps 1–2 need a `Presentation`/`Slide` graph this crate doesn't
/// model yet, and why step 3's cycle check is moot given an owned
/// `Vec<ShapeNode>` tree with no arena/back-edges to ever cycle through):
/// diagnose a `p:ph@idx` value that repeats among this part's *top-level*
/// shapes only — the same non-recursive scope
/// `xenon_layout::placeholder::placeholder_candidates` already uses, so
/// this diagnostic's scope matches exactly what SPEC-04's own
/// placeholder-matching resolution actually looks at. One diagnostic per
/// repeat occurrence (the 2nd, 3rd, … shape sharing a value), mirroring
/// [`Ctx::alloc_id`]'s own duplicate-id counting shape.
fn check_duplicate_placeholder_idx(
    part_name: &str,
    shapes: &[ShapeNode],
    diags: &mut Vec<Diagnostic>,
) {
    let mut seen: BTreeMap<u32, u32> = BTreeMap::new();
    for node in shapes {
        let idx = match node {
            ShapeNode::Shape(s) | ShapeNode::Connector(s) => s.ph.as_ref().and_then(|p| p.idx),
            ShapeNode::Picture(p) => p.ph.as_ref().and_then(|p| p.idx),
            ShapeNode::GraphicFrame(gf) => gf.ph.as_ref().and_then(|p| p.idx),
            ShapeNode::Group(_) => None,
        };
        let Some(idx) = idx else { continue };
        let count = seen.entry(idx).or_insert(0);
        if *count > 0 {
            diags.push(Diagnostic::DuplicatePlaceholder {
                part: part_name.to_string(),
                idx,
            });
        }
        *count += 1;
    }
}

/// Mine `a:blip@r:embed` / `@r:link` from the (bag-preserved)
/// `p:blipFill` (rel ids verbatim; target resolution is the rel graph's
/// job, never this module's).
fn mine_blip_rels(tree: &RawTree, ctx: &Ctx<'_>, pic: usize) -> (Option<String>, Option<String>) {
    let Some(blip_fill) = find_child(tree, &ctx.ns, pic, Family::Pml, b"blipFill") else {
        return (None, None);
    };
    let Some(blip) = find_child(tree, &ctx.ns, blip_fill, Family::Dml, b"blip") else {
        return (None, None);
    };
    let Some((attrs, _)) = elem_parts(tree, blip) else {
        return (None, None);
    };
    let mut embed = None;
    let mut link = None;
    for attr in attrs {
        match ctx.ns.attr_family(blip, &attr.name) {
            Some((Family::Rel, b"embed")) => embed = attr_value(&attr.value_raw).ok(),
            Some((Family::Rel, b"link")) => link = attr_value(&attr.value_raw).ok(),
            _ => {}
        }
    }
    (embed, link)
}

/// Mine `p:blipFill/a:srcRect`'s four inset attributes (`@l`/`@t`/`@r`/
/// `@b`, each `ST_Percentage` in Pct1000) from the same bag-preserved
/// `p:blipFill` [`mine_blip_rels`] already reaches into — the identical
/// "navigate to one specific child inside an otherwise-unmodeled bag
/// parent" shape, one level deeper (`a:srcRect` is `a:blip`'s own
/// sibling, not `a:blip`'s child). Absent element or absent individual
/// attribute both default to `0` per ECMA's own stated default for this
/// element — [`SrcRect`]'s own doc comment has the full account,
/// including why a parsed-negative value is kept verbatim, not clamped.
fn mine_src_rect(tree: &RawTree, ctx: &Ctx<'_>, pic: usize) -> SrcRect {
    let mut out = SrcRect::default();
    let Some(blip_fill) = find_child(tree, &ctx.ns, pic, Family::Pml, b"blipFill") else {
        return out;
    };
    let Some(src_rect) = find_child(tree, &ctx.ns, blip_fill, Family::Dml, b"srcRect") else {
        return out;
    };
    let Some((attrs, _)) = elem_parts(tree, src_rect) else {
        return out;
    };
    // `parse_num`'s own `None`/`Some(None)`/`Some(Some(v))` split
    // (absent/unparseable/parsed) collapses the first two into the same
    // `0` default here -- unlike `autofit_fields`'s own use of the
    // identical helper, an unparseable single crop side is not treated as
    // "reject the whole element" (there is no schema-invalid state a
    // partially-unparseable `a:srcRect` could put this struct into,
    // unlike a malformed `a:normAutofit` choice-group child): each side
    // degrades independently, REL-REQ-5's own "never fabricate, never
    // reject on adversarial input" posture applied per-attribute instead
    // of per-element.
    out.l_pct1000 = parse_num::<i32>(attrs, b"l").flatten().unwrap_or(0);
    out.t_pct1000 = parse_num::<i32>(attrs, b"t").flatten().unwrap_or(0);
    out.r_pct1000 = parse_num::<i32>(attrs, b"r").flatten().unwrap_or(0);
    out.b_pct1000 = parse_num::<i32>(attrs, b"b").flatten().unwrap_or(0);
    out
}

/// [`mine_src_rect`]'s own sibling, one level shallower: does
/// `p:blipFill/a:blip` (the same blip [`mine_blip_rels`] already reaches
/// into for `r:embed`/`r:link`) carry a direct `<a:grayscl/>` child —
/// ECMA-376 `CT_Blip`'s own `EG_ColorTransform` choice group. Real
/// siblings in that same choice group (`a:biLevel`/`a:duotone`/
/// `a:alphaModFix`/`a:alphaModOff`/etc.) are deliberately not recognized
/// here — narrow first slice, only the one element a real fixture
/// (`Test_Examples/pptx/oxpt_PB001-Input1.pptx` slide1's own
/// `slideLayout2.xml` decorative photo) actually needs. Absent
/// `p:blipFill`/`a:blip`, or a `a:blip` with no `a:grayscl` child at all
/// (the overwhelmingly common case), both read as `false` — REL-REQ-5:
/// never fabricate a color transform that was not actually authored.
fn mine_blip_grayscl(tree: &RawTree, ctx: &Ctx<'_>, pic: usize) -> bool {
    let Some(blip_fill) = find_child(tree, &ctx.ns, pic, Family::Pml, b"blipFill") else {
        return false;
    };
    let Some(blip) = find_child(tree, &ctx.ns, blip_fill, Family::Dml, b"blip") else {
        return false;
    };
    find_child(tree, &ctx.ns, blip, Family::Dml, b"grayscl").is_some()
}

/// Mine `p:graphicFrame/a:graphic/a:graphicData@uri` (a plain, non-
/// namespaced attribute) by navigation, the same node-walk style as
/// [`mine_blip_rels`] rather than a raw-text scan. `None` covers both "no
/// `a:graphic`/`a:graphicData`" and "`uri` absent/undecodable" — the
/// caller turns that into a diagnostic (the lift table marks it
/// required).
fn mine_graphic_uri(tree: &RawTree, ctx: &Ctx<'_>, frame: usize) -> Option<String> {
    let graphic = find_child(tree, &ctx.ns, frame, Family::Dml, b"graphic")?;
    let graphic_data = find_child(tree, &ctx.ns, graphic, Family::Dml, b"graphicData")?;
    let (attrs, _) = elem_parts(tree, graphic_data)?;
    match attr_decoded(attrs, b"uri") {
        Some(Some(uri)) => Some(uri),
        _ => None,
    }
}

/// Mine `p:graphicFrame/a:graphic/a:graphicData/a:tbl` into a typed
/// [`Table`] — see that struct's own doc comment (`crates/xenon-model/src/
/// tree.rs`) for the exact scope of what's mined vs left opaque, and
/// [`GraphicFrame::table`]'s own doc comment for why this is safe to add
/// without touching round-trip (a pure additional read over the same
/// nodes [`mine_graphic_uri`] above already walks — never a
/// `capture_children` call, never a bag mutation, same "mined copy" idiom
/// as that function; `ctx` is taken `&Ctx`, not `&mut Ctx`, for the
/// identical reason: nothing here allocates an id, pushes a diagnostic, or
/// spends any part of the DM-REQ-19 bag-ceiling budget).
///
/// Does not itself check `a:graphicData@uri` against the table URI (same
/// "let the shape of the content decide" posture
/// `xenon-core::table::table_in_graphic_frame_bag`'s own doc comment
/// argues against for a *caller-classified* bag scan — the difference
/// here is this function has no external caller to rely on, so it simply
/// looks for `a:tbl` itself: absent on a chart/SmartArt/OLE frame in
/// practice since none of those graphic-data kinds nest a
/// `a:tbl`-shaped child, so the `None` this returns for "not a table"
/// and the `None` it would return for "a same-named-but-different-
/// namespace element" are the same value for the same reason a missing
/// child is always `None` here — `is_elem` already checks the
/// `a:`/DrawingML namespace, not just the local name).
fn mine_table(tree: &RawTree, ctx: &Ctx<'_>, frame: usize) -> Option<Table> {
    let graphic = find_child(tree, &ctx.ns, frame, Family::Dml, b"graphic")?;
    let graphic_data = find_child(tree, &ctx.ns, graphic, Family::Dml, b"graphicData")?;
    let tbl = find_child(tree, &ctx.ns, graphic_data, Family::Dml, b"tbl")?;

    let tbl_grid = find_child(tree, &ctx.ns, tbl, Family::Dml, b"tblGrid")?;
    let (_, grid_children) = elem_parts(tree, tbl_grid)?;
    let mut col_widths_emu = Vec::new();
    for &col in grid_children {
        if !ctx.ns.is_elem(tree, col, Family::Dml, b"gridCol") {
            continue;
        }
        let Some((attrs, _)) = elem_parts(tree, col) else {
            continue;
        };
        if let Some(Some(w)) = parse_num::<i64>(attrs, b"w") {
            col_widths_emu.push(w);
        }
    }
    // Nothing to lay a grid out with -- REL-REQ-5: never a half-built
    // `Table` with an empty grid (mirrors `table_in_graphic_frame_bag`'s
    // identical guard).
    if col_widths_emu.is_empty() {
        return None;
    }

    let (_, tbl_children) = elem_parts(tree, tbl)?;
    let mut rows = Vec::new();
    for &tr in tbl_children {
        if !ctx.ns.is_elem(tree, tr, Family::Dml, b"tr") {
            continue;
        }
        rows.push(mine_table_row(tree, ctx, tr));
    }

    Some(Table {
        col_widths_emu,
        rows,
    })
}

/// One `a:tr`, mined as part of [`mine_table`].
fn mine_table_row(tree: &RawTree, ctx: &Ctx<'_>, tr: usize) -> TableRow {
    let Some((attrs, children)) = elem_parts(tree, tr) else {
        return TableRow {
            height_emu: 0,
            cells: Vec::new(),
        };
    };
    let height_emu = parse_num::<i64>(attrs, b"h").flatten().unwrap_or(0);
    let mut cells = Vec::new();
    for &tc in children {
        if !ctx.ns.is_elem(tree, tc, Family::Dml, b"tc") {
            continue;
        }
        cells.push(mine_table_cell(tree, ctx, tc));
    }
    TableRow { height_emu, cells }
}

/// One `a:tc`, mined as part of [`mine_table`]. Absent `a:txBody` mines as
/// zero paragraphs (legal, common — e.g. a banded table's own corner
/// cell), never an error.
fn mine_table_cell(tree: &RawTree, ctx: &Ctx<'_>, tc: usize) -> TableCell {
    let mut paragraphs = Vec::new();
    if let Some(txbody) = find_child(tree, &ctx.ns, tc, Family::Dml, b"txBody") {
        if let Some((_, children)) = elem_parts(tree, txbody) {
            for &p in children {
                if !ctx.ns.is_elem(tree, p, Family::Dml, b"p") {
                    continue;
                }
                paragraphs.push(mine_table_paragraph(tree, ctx, p));
            }
        }
    }
    TableCell { paragraphs }
}

/// One `a:p`'s own `a:r*` runs, mined as part of [`mine_table`]. A run
/// with no `a:t` at all mines as an empty-text entry rather than being
/// dropped (see [`TableRun`]'s own doc comment).
fn mine_table_paragraph(tree: &RawTree, ctx: &Ctx<'_>, p: usize) -> Vec<TableRun> {
    let mut runs = Vec::new();
    let Some((_, children)) = elem_parts(tree, p) else {
        return runs;
    };
    for &r in children {
        if !ctx.ns.is_elem(tree, r, Family::Dml, b"r") {
            continue;
        }
        let text = find_child(tree, &ctx.ns, r, Family::Dml, b"t")
            .and_then(|t| element_text(tree, t).ok())
            .unwrap_or_default();
        let sz_centipt = find_child(tree, &ctx.ns, r, Family::Dml, b"rPr")
            .and_then(|rpr| elem_parts(tree, rpr))
            .and_then(|(attrs, _)| parse_num::<i32>(attrs, b"sz"))
            .flatten();
        runs.push(TableRun { text, sz_centipt });
    }
    runs
}

/// [`mine_graphic_uri`]'s own one-level-deeper sibling: `p:graphicFrame/
/// a:graphic/a:graphicData/p:oleObj@spid` (`p:`-namespaced — `CT_OleObject`
/// is a PresentationML type, ECMA-376 §19.3.2.4), same node-walk-then-
/// attr-read shape, feeding [`crate::tree::GraphicFrame::ole_spid`] (see
/// that field's own doc comment for why this is not folded into
/// [`mine_graphic_uri`]/[`GraphicRef`] itself). `None` whenever `p:oleObj`
/// is absent at this frame at all (every non-OLE graphic-data kind) or
/// present without a decodable `spid` — never a diagnostic of its own:
/// unlike `uri` (required by the lift table), `spid` is this reader's own
/// best-effort extra, an absent/malformed one just means no VML preview
/// can ever be looked up for this frame, not a lift-table violation.
fn mine_ole_spid(tree: &RawTree, ctx: &Ctx<'_>, frame: usize) -> Option<String> {
    let graphic = find_child(tree, &ctx.ns, frame, Family::Dml, b"graphic")?;
    let graphic_data = find_child(tree, &ctx.ns, graphic, Family::Dml, b"graphicData")?;
    let ole_obj = find_child(tree, &ctx.ns, graphic_data, Family::Pml, b"oleObj")?;
    let (attrs, _) = elem_parts(tree, ole_obj)?;
    match attr_decoded(attrs, b"spid") {
        Some(Some(spid)) => Some(spid),
        _ => None,
    }
}

// ---------------------------------------------------------------- trials

/// Cheap shape-candidate trial (no construction, no id allocation): is
/// this node a P0 shape kind the lift can own at this depth? Pushes the
/// anomaly diagnostics (depth bound, unusable `cNvPr`); out-of-subset
/// kinds return `false` silently.
fn shape_liftable(tree: &RawTree, ctx: &mut Ctx<'_>, node: usize, depth: u32) -> bool {
    let Some((Family::Pml, local)) = ctx.ns.elem_name(tree, node) else {
        return false;
    };
    let nv_local: &[u8] = match local {
        b"sp" => b"nvSpPr",
        b"pic" => b"nvPicPr",
        b"grpSp" => b"nvGrpSpPr",
        b"cxnSp" => b"nvCxnSpPr",
        b"graphicFrame" => b"nvGraphicFramePr",
        _ => return false,
    };
    if depth > MAX_GROUP_DEPTH {
        ctx.diags.push(Diagnostic::InvalidStructure {
            detail: format!(
                "{}: shape nested beyond the DFS depth bound ({MAX_GROUP_DEPTH}); \
                 subtree preserved opaque",
                ctx.part
            ),
        });
        return false;
    }
    // SPEC-14 `max_shapes` ceiling: checked before the (slightly more
    // expensive) cNvPr@id trial below, cheaply short-circuiting further
    // work once the ceiling is already hit (Panic-freedom argument (c):
    // ceilings precede work proportional to untrusted values). One
    // `resource-limit` diagnostic total, not one per excess candidate.
    if ctx.shape_count >= MAX_SHAPES_PER_SLIDE {
        if !ctx.shapes_breach_diagnosed {
            ctx.shapes_breach_diagnosed = true;
            ctx.diags.push(Diagnostic::ResourceLimit {
                part: ctx.part.to_string(),
                detail: format!(
                    "shapes in this part's shape tree exceed {MAX_SHAPES_PER_SLIDE} \
                     (max_shapes); further shapes preserved unknown"
                ),
            });
        }
        return false;
    }
    let local_name = String::from_utf8_lossy(local).into_owned();
    if cnvpr_id_parses(tree, ctx, node, nv_local) {
        ctx.shape_count += 1;
        true
    } else {
        // `raw: ""` — `cnvpr_id_parses` is a yes/no trial over a nested
        // element chain; the failing id value (absent, undecodable, or
        // non-u32, three levels down) is not recoverable at this site
        // without re-walking the chain, and this site's honest knowledge
        // is "no parseable id exists".
        ctx.invalid_value(
            "p:cNvPr/@id",
            String::new(),
            InvalidValueHandling::ElementSkipped,
            format!(
                "{}: p:{local_name} without a parseable cNvPr@id; preserved unknown",
                ctx.part
            ),
        );
        false
    }
}

/// Trial + fields of one run candidate (`a:r` / `a:br` / `a:fld`):
/// `None` = not liftable (stays in the paragraph's bag). Deterministic —
/// the builder calls it again after capture and gets the same answer.
fn run_fields(
    tree: &RawTree,
    ns: &NsIndex,
    node: usize,
) -> Option<(RunKind, String, Option<usize>)> {
    let (family, local) = ns.elem_name(tree, node)?;
    if family != Family::Dml {
        return None;
    }
    match local {
        b"br" => Some((RunKind::LineBreak, String::new(), None)),
        b"r" => {
            let t = find_child(tree, ns, node, Family::Dml, b"t");
            let text = match t {
                Some(t_node) => element_text(tree, t_node).ok()?,
                None => String::new(),
            };
            Some((RunKind::Text, text, t))
        }
        b"fld" => {
            let t = find_child(tree, ns, node, Family::Dml, b"t");
            let text = match t {
                Some(t_node) => element_text(tree, t_node).ok()?,
                None => String::new(),
            };
            let (attrs, _) = elem_parts(tree, node)?;
            // @id is the field's round-trip-verbatim identity (B.3 row);
            // without it the run has no typed form and stays opaque.
            let guid = match attr_decoded(attrs, b"id") {
                Some(Some(g)) => g,
                _ => return None,
            };
            let ftype = match attr_decoded(attrs, b"type") {
                Some(Some(s)) => Some(s),
                Some(None) => return None,
                None => None,
            };
            Some((RunKind::Field { ftype, guid }, text, t))
        }
        _ => None,
    }
}

/// Trial + fields of an `a:off`/`a:chOff` leaf: liftable only when both
/// coordinates parse and the element is childless (a leaf with children
/// would lose bytes if typed).
fn point_fields(tree: &RawTree, node: usize) -> Option<(i64, i64, Vec<RawAttr>)> {
    let (attrs, children) = elem_parts(tree, node)?;
    if !children.is_empty() {
        return None;
    }
    let x = parse_num::<i64>(attrs, b"x")??;
    let y = parse_num::<i64>(attrs, b"y")??;
    Some((x, y, residual_attrs(attrs, &[b"x" as &[u8], b"y"])))
}

/// Trial + fields of an `a:ext`/`a:chExt` leaf.
fn size_fields(tree: &RawTree, node: usize) -> Option<(i64, i64, Vec<RawAttr>)> {
    let (attrs, children) = elem_parts(tree, node)?;
    if !children.is_empty() {
        return None;
    }
    let cx = parse_num::<i64>(attrs, b"cx")??;
    let cy = parse_num::<i64>(attrs, b"cy")??;
    Some((cx, cy, residual_attrs(attrs, &[b"cx" as &[u8], b"cy"])))
}

/// `a:lnSpc`/`a:spcBef`/`a:spcAft`'s own resolved value: the wrapper's
/// first recognized child (`a:spcPct` or `a:spcPts`, document order),
/// itself required to be a childless leaf with a parseable `@val` —
/// `None` when neither child is present, the matched child is not a
/// leaf, or its `@val` fails to parse (the whole wrapper then stays raw
/// in `a:pPr`'s own bag, same "preserve authored value beats a lossy
/// guess" posture every other typed leaf here follows). Does not itself
/// re-verify the caller-guaranteed wrapper name (mirrors [`point_fields`]
/// in that respect).
fn spacing_wrapper_value(tree: &RawTree, ns: &NsIndex, node: usize) -> Option<PctOrPts> {
    let (_, children) = elem_parts(tree, node)?;
    for &c in children {
        match ns.elem_name(tree, c) {
            Some((Family::Dml, b"spcPct")) => {
                let (attrs, grand) = elem_parts(tree, c)?;
                return if grand.is_empty() {
                    Some(PctOrPts::Pct(parse_num::<i32>(attrs, b"val")??))
                } else {
                    None
                };
            }
            Some((Family::Dml, b"spcPts")) => {
                let (attrs, grand) = elem_parts(tree, c)?;
                return if grand.is_empty() {
                    Some(PctOrPts::Pts(parse_num::<i32>(attrs, b"val")??))
                } else {
                    None
                };
            }
            _ => {}
        }
    }
    None
}

/// A childless leaf's `@val` as `i32` (`a:buSzPct`/`a:buSzPts`, direct
/// `a:pPr` children unlike the wrapped spacing shape — see
/// [`spacing_wrapper_value`]'s own doc comment): `None` when the leaf has
/// element children or `@val` fails to parse.
fn leaf_val_i32(tree: &RawTree, node: usize) -> Option<i32> {
    let (attrs, children) = elem_parts(tree, node)?;
    if !children.is_empty() {
        return None;
    }
    parse_num::<i32>(attrs, b"val")?
}

/// `a:buNone`/`a:buChar`/`a:buAutoNum` (SPEC-01 §16 `a:pPr` table's
/// "bullet" row): `None` when the node is not one of the three recognized
/// bullet-kind elements, has element children of its own (none of the
/// three define any), or (for `a:buChar`/`a:buAutoNum`) its own required
/// attribute is absent/unparseable. See [`crate::tree::BulletKind`]'s own
/// doc comment for why `@type` is typed as a plain string.
fn bullet_fields(tree: &RawTree, ns: &NsIndex, node: usize) -> Option<(BulletKind, Vec<RawAttr>)> {
    let (attrs, children) = elem_parts(tree, node)?;
    if !children.is_empty() {
        return None;
    }
    match ns.elem_name(tree, node) {
        Some((Family::Dml, b"buNone")) => Some((BulletKind::None, residual_attrs(attrs, &[]))),
        Some((Family::Dml, b"buChar")) => {
            let ch = match attr_decoded(attrs, b"char") {
                Some(Some(s)) => s,
                _ => return None,
            };
            Some((
                BulletKind::Char(ch),
                residual_attrs(attrs, &[b"char" as &[u8]]),
            ))
        }
        Some((Family::Dml, b"buAutoNum")) => {
            let scheme = match attr_decoded(attrs, b"type") {
                Some(Some(s)) => s,
                _ => return None,
            };
            let start_at = match parse_num::<i32>(attrs, b"startAt") {
                None => None,
                Some(Some(v)) => Some(v),
                Some(None) => return None,
            };
            Some((
                BulletKind::AutoNum { scheme, start_at },
                residual_attrs(attrs, &[b"type" as &[u8], b"startAt"]),
            ))
        }
        _ => None,
    }
}

/// `a:buFont@typeface`: `None` when the leaf has element children or
/// `@typeface` is absent/unparseable.
fn bullet_font_fields(tree: &RawTree, node: usize) -> Option<(String, Vec<RawAttr>)> {
    let (attrs, children) = elem_parts(tree, node)?;
    if !children.is_empty() {
        return None;
    }
    let typeface = match attr_decoded(attrs, b"typeface") {
        Some(Some(s)) => s,
        _ => return None,
    };
    Some((typeface, residual_attrs(attrs, &[b"typeface" as &[u8]])))
}

/// `a:latin`/`a:ea`/`a:cs` (SPEC-01 `a:rPr` table's combined "typeface"
/// row, ECMA `CT_TextFont`): `None` when the leaf has element children of
/// its own (none of the three define any) or `@typeface` is
/// absent/unparseable.
fn font_face_fields(tree: &RawTree, node: usize) -> Option<(String, Vec<RawAttr>)> {
    let (attrs, children) = elem_parts(tree, node)?;
    if !children.is_empty() {
        return None;
    }
    let typeface = match attr_decoded(attrs, b"typeface") {
        Some(Some(s)) => s,
        _ => return None,
    };
    Some((typeface, residual_attrs(attrs, &[b"typeface" as &[u8]])))
}

/// SPEC-01's `ColorSpec` type: the single `EG_ColorChoice` child a color
/// wrapper (`a:solidFill`, `a:highlight`, `a:buClr`) carries, resolved to
/// its base [`ColorValue`] — see [`crate::tree::ColorSpec`]'s own doc
/// comment for why the matched color element is deliberately *not*
/// required to be childless the way [`spacing_wrapper_value`]'s own
/// matched leaf is. `None` when no recognized color-choice child is found
/// (a legitimate non-`ColorSpec` alternative at the same slot, e.g.
/// `a:noFill`/`a:gradFill`/`a:blipFill`/`a:pattFill`/`a:grpFill` as
/// `a:solidFill`'s sibling, or `a:buClrTx` as `a:buClr`'s) or the matched
/// element's own required attribute(s) fail to parse (an authored
/// anomaly — the whole wrapper then stays raw in its parent's bag, same
/// "preserve authored value beats a lossy guess" posture every other
/// typed leaf here follows).
fn color_choice_fields(tree: &RawTree, ns: &NsIndex, node: usize) -> Option<ColorValue> {
    let (_, children) = elem_parts(tree, node)?;
    for &c in children {
        let value = match ns.elem_name(tree, c) {
            Some((Family::Dml, b"schemeClr")) => {
                let (attrs, _) = elem_parts(tree, c)?;
                match attr_decoded(attrs, b"val") {
                    Some(Some(v)) => ColorValue::Scheme(v),
                    _ => return None,
                }
            }
            Some((Family::Dml, b"srgbClr")) => {
                let (attrs, _) = elem_parts(tree, c)?;
                match attr_decoded(attrs, b"val") {
                    Some(Some(v)) => ColorValue::Srgb(v),
                    _ => return None,
                }
            }
            Some((Family::Dml, b"sysClr")) => {
                let (attrs, _) = elem_parts(tree, c)?;
                let name = match attr_decoded(attrs, b"val") {
                    Some(Some(v)) => v,
                    _ => return None,
                };
                let last_clr = match attr_decoded(attrs, b"lastClr") {
                    None => None,
                    Some(Some(v)) => Some(v),
                    Some(None) => return None,
                };
                ColorValue::Sys { name, last_clr }
            }
            Some((Family::Dml, b"prstClr")) => {
                let (attrs, _) = elem_parts(tree, c)?;
                match attr_decoded(attrs, b"val") {
                    Some(Some(v)) => ColorValue::Preset(v),
                    _ => return None,
                }
            }
            Some((Family::Dml, b"hslClr")) => {
                let (attrs, _) = elem_parts(tree, c)?;
                let hue = parse_num::<i32>(attrs, b"hue")??;
                let sat = parse_num::<i32>(attrs, b"sat")??;
                let lum = parse_num::<i32>(attrs, b"lum")??;
                ColorValue::Hsl { hue, sat, lum }
            }
            Some((Family::Dml, b"scrgbClr")) => {
                let (attrs, _) = elem_parts(tree, c)?;
                let r = parse_num::<i32>(attrs, b"r")??;
                let g = parse_num::<i32>(attrs, b"g")??;
                let b_val = parse_num::<i32>(attrs, b"b")??;
                ColorValue::ScRgb { r, g, b: b_val }
            }
            _ => continue,
        };
        return Some(value);
    }
    None
}

/// `a:hlinkClick` (SPEC-01 `a:rPr` table's hyperlink row, ECMA
/// `CT_Hyperlink`): [`crate::tree::HlinkClick`]'s own trial — `None` when
/// the element has element children of its own (`a:snd`/`a:extLst`,
/// `CT_Hyperlink`'s only two, neither modeled — same "trial fails on
/// unmodeled children" posture [`font_face_fields`]'s own doc comment
/// already takes) or `@r:id` (Family::Rel, local name `id`) is absent —
/// `CT_Hyperlink`'s own `@r:id` is itself OPTIONAL (an action-only
/// hyperlink, e.g. `action="ppaction://hlinksldjump"`, carries no
/// relationship at all), so an element genuinely present but carrying no
/// relationship id is a real, legal ECMA shape this crate does not type —
/// it stays raw in [`crate::tree::RunProps::unknown`], same "preserve
/// authored value beats a lossy guess" posture every other typed leaf
/// here follows. Namespace-resolved via `ns.attr_family` (not a hardcoded
/// `b"r:id"` byte match) since XML does not require the relationships
/// namespace be bound to literally the `r` prefix, even though every real
/// corpus fixture does so — the same posture this function's own
/// predecessor, `mine_hlink_rel`, already took.
fn hlink_click_fields(tree: &RawTree, ns: &NsIndex, node: usize) -> Option<(String, Vec<RawAttr>)> {
    let (attrs, children) = elem_parts(tree, node)?;
    if !children.is_empty() {
        return None;
    }
    let r_id_attr = attrs
        .iter()
        .find(|a| matches!(ns.attr_family(node, &a.name), Some((Family::Rel, b"id"))))?;
    let r_id = attr_value(&r_id_attr.value_raw).ok()?;
    Some((r_id, residual_attrs(attrs, &[r_id_attr.name.as_slice()])))
}

/// Write-time JIT existence check, mirroring
/// [`scan_sp_pr_fill_and_ln`]'s own "throwaway [`NsIndex`], on-demand
/// scan" idiom (that function's own doc comment) one level down: true
/// when `rpr_node`'s own direct children include a namespace-resolved
/// `a:hlinkClick`, regardless of whether [`build_run_props`]'s own trial
/// actually typed it into [`crate::tree::RunProps::hlink_click`] (a
/// non-childless `a:hlinkClick`, or one missing `@r:id` —
/// [`hlink_click_fields`]'s own doc comment — fails that trial and stays
/// in [`crate::tree::RunProps::unknown`] instead).
/// [`crate::edit::set_run_hyperlink_and_reserialize`]'s own defensive
/// guard against silently inserting a SECOND `a:hlinkClick` alongside one
/// already present but untyped — see that primitive's own
/// `EditError::UnsupportedExistingHyperlink` doc comment.
pub(crate) fn scan_rpr_has_hlink_click(tree: &RawTree, rpr_node: usize) -> bool {
    let ns = NsIndex::build(tree);
    find_child(tree, &ns, rpr_node, Family::Dml, b"hlinkClick").is_some()
}

/// `a:tabLst` (SPEC-01 §16 `a:pPr` table): every `a:tab` child must itself
/// be a childless leaf with a parseable `@pos` (and optional `@algn`) for
/// the whole list to lift; a single bad entry, or any non-`a:tab` element
/// child, fails the *whole* `a:tabLst` back to `a:pPr`'s bag. Interleaved
/// non-element children (whitespace between pretty-printed `<a:tab/>`
/// entries) are skipped, not a failure — see
/// [`crate::tree::TabList`]'s own doc comment for why that's still
/// loss-free.
fn tab_lst_fields(tree: &RawTree, ns: &NsIndex, node: usize) -> Option<Vec<TabStop>> {
    let (_, children) = elem_parts(tree, node)?;
    let mut stops = Vec::with_capacity(children.len());
    for &c in children {
        if !matches!(tree.node(c).kind, RawKind::Element { .. }) {
            continue;
        }
        if !ns.is_elem(tree, c, Family::Dml, b"tab") {
            return None;
        }
        let (attrs, grand) = elem_parts(tree, c)?;
        if !grand.is_empty() {
            return None;
        }
        let pos = parse_num::<i64>(attrs, b"pos")??;
        let algn = match attr_decoded(attrs, b"algn") {
            None => None,
            Some(Some(s)) => Some(tab_algn_kind(&s)?),
            Some(None) => return None,
        };
        stops.push(TabStop {
            pos,
            algn,
            unknown_attrs: residual_attrs(attrs, &[b"pos" as &[u8], b"algn"]),
            at: ChildRef {
                ordinal: stops.len() as u32,
                node: c,
            },
        });
    }
    Some(stops)
}

/// `a:normAutofit`/`a:spAutoFit`/`a:noAutofit`: `None` when the node is
/// not one of the three, has element children of its own (none of the
/// three define any), or (for `a:normAutofit`) an authored
/// `@fontScale`/`@lnSpcReduction` fails to parse (absent defaults to the
/// table's own `100000`/`0`, same posture [`xfrm_attr_fields`] already
/// follows for `@rot`).
fn autofit_fields(tree: &RawTree, ns: &NsIndex, node: usize) -> Option<AutofitKind> {
    let (attrs, children) = elem_parts(tree, node)?;
    if !children.is_empty() {
        return None;
    }
    match ns.elem_name(tree, node) {
        Some((Family::Dml, b"noAutofit")) => Some(AutofitKind::None),
        Some((Family::Dml, b"spAutoFit")) => Some(AutofitKind::Shape),
        Some((Family::Dml, b"normAutofit")) => {
            let font_scale_pct1000 = match parse_num::<i32>(attrs, b"fontScale") {
                None => 100_000,
                Some(Some(v)) => v,
                Some(None) => return None,
            };
            let ln_spc_reduction_pct1000 = match parse_num::<i32>(attrs, b"lnSpcReduction") {
                None => 0,
                Some(Some(v)) => v,
                Some(None) => return None,
            };
            Some(AutofitKind::Normal {
                font_scale_pct1000,
                ln_spc_reduction_pct1000,
            })
        }
        _ => None,
    }
}

/// On-demand re-check: does `body_pr_node` (an `a:bodyPr` node whose own
/// attribute trial already succeeded --
/// [`crate::edit::EditError::ShapeHasNoBodyPr`] covers the "attrs
/// themselves failed" case one level up) have a genuine
/// `a:noAutofit`/`a:normAutofit`/`a:spAutoFit` child element in the raw
/// XML, independent of whether [`autofit_fields`]'s own trial succeeded on
/// it -- the identical ambiguity [`paragraph_has_ppr_element`]'s own doc
/// comment already states one choice-group over (`a:pPr`'s presence there
/// vs. this choice group's own three possible tag names here):
/// [`crate::tree::BodyPr::autofit`] reads `None` both when no such element
/// exists at all AND when one exists but failed its own trial (non-empty
/// children, or an unparseable `a:normAutofit@fontScale`/
/// `@lnSpcReduction`) -- the two need different treatment on a
/// fresh-insert path, the former safe to synthesize a brand-new autofit
/// child into, the latter NOT (a second, schema-invalid `EG_TextAutofit`
/// choice-group sibling). A throwaway [`NsIndex`] rebuild, the same
/// on-demand-scan-at-edit-time posture [`paragraph_has_ppr_element`]'s own
/// doc comment already establishes.
pub(crate) fn body_pr_has_autofit_element(tree: &RawTree, body_pr_node: usize) -> bool {
    let ns = NsIndex::build(tree);
    let Some((_, children)) = elem_parts(tree, body_pr_node) else {
        return false;
    };
    children.iter().any(|&c| {
        let Some((Family::Dml, local)) = ns.elem_name(tree, c) else {
            return false;
        };
        matches!(local, b"noAutofit" | b"spAutoFit" | b"normAutofit")
    })
}

/// `body_pr_node`'s own `a:prstTxWarp` child, if any --
/// [`crate::emit::emit_body_pr_autofit`]'s own fresh-insert placement
/// anchor: `CT_TextBodyProperties`'s own fixed sequence is `prstTxWarp?,
/// (noAutofit|normAutofit|spAutoFit)?, scene3d?, (sp3d|flatTx)?, extLst?`
/// (ECMA-376 confirmed directly against the schema -- not itself cited
/// anywhere in this repo's own specs/*.tex files, the same "flag a general
/// ECMA constraint honestly rather than invent a local citation that
/// doesn't exist" posture this crate already takes for `CT_TextBody`'s
/// analogous sequence one level up) -- `a:prstTxWarp` is the ONE element
/// that ever schema-precedes the autofit choice group, so this is the one
/// anchor a fresh insert needs to splice AFTER; every other possible
/// sibling schema-FOLLOWS the autofit slot regardless of whether
/// `a:prstTxWarp` itself is present. `a:prstTxWarp` stays permanently
/// unmodeled ([`crate::tree::BodyPr`]'s own doc comment, SPEC-01 §16's "U
/// (declared A-row)"), so this is a throwaway, on-demand scan, never a
/// typed field -- the identical write-time-JIT posture
/// [`scan_sp_pr_fill_and_ln`]'s own doc comment already establishes for an
/// analogous positional-anchor lookup one struct over.
pub(crate) fn body_pr_prst_tx_warp_node(tree: &RawTree, body_pr_node: usize) -> Option<usize> {
    let ns = NsIndex::build(tree);
    find_child(tree, &ns, body_pr_node, Family::Dml, b"prstTxWarp")
}

/// Trial + typed attrs of `a:xfrm`. An authored-but-unparseable typed
/// attribute fails the whole xfrm into the spPr bag (the authored value
/// is preserved there — "preserve authored value" beats a lossy guess).
fn xfrm_attr_fields(tree: &RawTree, node: usize) -> Option<(i32, bool, bool, Vec<RawAttr>)> {
    let (attrs, _) = elem_parts(tree, node)?;
    let rot = match parse_num::<i32>(attrs, b"rot") {
        None => 0,
        Some(Some(v)) => v,
        Some(None) => return None,
    };
    let flip_h = match parse_bool(attrs, b"flipH") {
        None => false,
        Some(Some(v)) => v,
        Some(None) => return None,
    };
    let flip_v = match parse_bool(attrs, b"flipV") {
        None => false,
        Some(Some(v)) => v,
        Some(None) => return None,
    };
    let residual = residual_attrs(attrs, &[b"rot" as &[u8], b"flipH", b"flipV"]);
    Some((rot, flip_h, flip_v, residual))
}

/// `p:spPr/a:scene3d/a:camera[@prst="orthographicFront"]/a:rot[@lat="0"]
/// [@lon="0"][@rev=N, N != 0]` -- ECMA-376's `a:scene3d/a:camera`
/// (`CT_Camera`) is ordinarily a genuine 3-D projection (nonzero `lat`/
/// `lon` tilt the camera off the shape's own viewing axis), permanently
/// out of this engine's P0 subset and left in [`SpPr::unknown`]
/// unmodeled, same as every other effect-properties child. The one
/// documented exception real PowerPoint itself renders specially:
/// `prst="orthographicFront"` with `lat="0" lon="0"` (no actual 3-D tilt
/// at all -- the camera looks straight on) plus a nonzero `rev`
/// (revolution about the camera's own viewing axis, the one axis a pure
/// front-on orthographic camera can turn without any perspective/
/// projection math) is mathematically -- and, confirmed by this
/// function's own real-PowerPoint-COM-automation pixel comparison
/// against `Test_Examples/pptx/lo_oox_camera-rotation-revolution-
/// nonwps.pptx` (its own "TextBox 3"/"Rectangle 4" shapes, `rev`
/// `5400000`/`18300000` respectively, neither carrying an `a:xfrm@rot`
/// of its own) -- visually identical to a plain 2-D `a:xfrm@rot`
/// rotation of the shape's own content.
///
/// **Direction/sign, empirically measured, not assumed from the ECMA
/// text (which does not state it):** `a:camera/a:rot@rev` turns out to
/// be the OPPOSITE sense from `a:xfrm@rot` (clockwise-positive, this
/// crate's own established convention -- see [`Xfrm::rot_60kdeg`]'s own
/// doc comment). `rev="5400000"` (90 deg) on the fixture's own textbox
/// renders real PowerPoint text reading bottom-to-top (a 90-degree
/// COUNTERCLOCKWISE turn, i.e. -90 deg in this crate's convention);
/// `rev="18300000"` (305 deg) on the fixture's own rectangle measured,
/// via that same real-PowerPoint PNG export (corner-pixel extraction,
/// consistent across all four corners to within 0.5 deg), as a
/// +54.9-degree CLOCKWISE tilt -- `-305 mod 360 = 55`, matching within
/// measurement noise. Both fixture shapes independently confirm the same
/// rule: **effective 2-D rotation = -rev**, fed into the exact same
/// [`Xfrm::rot_60kdeg`] field/downstream pipeline `a:xfrm@rot` itself
/// already uses (`xenon_layout::affine::normalize_rot_60k`'s own
/// mod-circle normalization included) -- not a parallel rotation
/// mechanism. `wrapping_neg` rather than a checked negation: same "any
/// i32 accepted, no upper/lower bound enforced" tolerance
/// [`xfrm_attr_fields`]'s own `rot`
/// already extends to `a:xfrm@rot` itself; negation overflow is only
/// reachable at `rev == i32::MIN`, a value no real authoring tool would
/// ever produce, and wrapping is a silent, bounded, panic-free degrade
/// (REL-REQ-5), never a fabricated substitute value.
///
/// Returns `None` -- "no rotation from this source", never a guess
/// (REL-REQ-5) -- for every other `a:scene3d` shape: a different camera
/// preset, nonzero `lat`/`lon` (a genuine 3-D tilt this engine does not
/// implement), a `rev` of exactly `0` (no revolution authored, nothing
/// to contribute), a missing/unparseable `rev`/`lat`/`lon`, or no
/// qualifying `a:scene3d`/`a:camera`/`a:rot` structure at all. This is a
/// **read-only peek**, never run through [`capture_children`]'s own
/// claim mechanism -- `a:scene3d` always stays in [`SpPr::unknown`],
/// byte-verbatim, regardless of whether this function finds anything in
/// it (see [`build_sppr`]'s own doc comment for why: the identical
/// "throwaway, on-demand, never claims the bag entry" posture
/// [`scan_sp_pr_fill_and_ln`] already established for `a:solidFill`/
/// `a:ln`, one level up).
fn scene3d_camera_rot_60kdeg(tree: &RawTree, ns: &NsIndex, sp_pr_node: usize) -> Option<i32> {
    let scene3d = find_child(tree, ns, sp_pr_node, Family::Dml, b"scene3d")?;
    let camera = find_child(tree, ns, scene3d, Family::Dml, b"camera")?;
    let (camera_attrs, _) = elem_parts(tree, camera)?;
    let prst = attr_decoded(camera_attrs, b"prst")??;
    if prst != "orthographicFront" {
        return None;
    }
    let rot_node = find_child(tree, ns, camera, Family::Dml, b"rot")?;
    let (rot_attrs, _) = elem_parts(tree, rot_node)?;
    let lat = match parse_num::<i32>(rot_attrs, b"lat") {
        None => 0,
        Some(Some(v)) => v,
        Some(None) => return None,
    };
    let lon = match parse_num::<i32>(rot_attrs, b"lon") {
        None => 0,
        Some(Some(v)) => v,
        Some(None) => return None,
    };
    let rev = match parse_num::<i32>(rot_attrs, b"rev") {
        None => 0,
        Some(Some(v)) => v,
        Some(None) => return None,
    };
    if lat != 0 || lon != 0 || rev == 0 {
        return None;
    }
    Some(rev.wrapping_neg())
}

/// Trial output of one `a:rPr` candidate's typed *attributes* (SPEC-01
/// §16 table; no children this slice — see [`RunProps`]'s own doc
/// comment for what stays in the bag). Bundled in a struct rather than a
/// 10-tuple purely for readability at the call site.
struct RunPropsAttrs {
    sz_centipt: Option<i32>,
    bold: Option<bool>,
    italic: Option<bool>,
    underline: Option<UnderlineKind>,
    strike: Option<StrikeKind>,
    tracking_centipt: Option<i32>,
    baseline_pct1000: Option<i32>,
    caps: Option<CapsKind>,
    lang: Option<String>,
    alt_lang: Option<String>,
    residual: Vec<RawAttr>,
}

/// Trial + typed attributes of `a:rPr`. Same "preserve authored value
/// beats a lossy guess" rule [`xfrm_attr_fields`] follows: an
/// authored-but-unparseable typed attribute (an unrecognized `@u`/
/// `@strike`/`@cap` value, or a non-numeric `@sz`/`@spc`/`@baseline`/
/// non-boolean `@b`/`@i`) fails the *whole* `a:rPr` back to its parent's
/// bag rather than silently dropping just that one attribute. An `a:rPr`
/// with none of these attributes authored (e.g. a bare `<a:rPr
/// lang="en-US"/>`) still lifts fine — every field simply reads `None`.
fn run_props_attr_fields(tree: &RawTree, node: usize) -> Option<RunPropsAttrs> {
    let (attrs, _) = elem_parts(tree, node)?;
    let sz_centipt = match parse_num::<i32>(attrs, b"sz") {
        None => None,
        Some(Some(v)) => Some(v),
        Some(None) => return None,
    };
    let bold = match parse_bool(attrs, b"b") {
        None => None,
        Some(Some(v)) => Some(v),
        Some(None) => return None,
    };
    let italic = match parse_bool(attrs, b"i") {
        None => None,
        Some(Some(v)) => Some(v),
        Some(None) => return None,
    };
    let underline = match attr_decoded(attrs, b"u") {
        None => None,
        Some(Some(s)) => Some(underline_kind(&s)?),
        Some(None) => return None,
    };
    let strike = match attr_decoded(attrs, b"strike") {
        None => None,
        Some(Some(s)) => Some(strike_kind(&s)?),
        Some(None) => return None,
    };
    let tracking_centipt = match parse_num::<i32>(attrs, b"spc") {
        None => None,
        Some(Some(v)) => Some(v),
        Some(None) => return None,
    };
    let baseline_pct1000 = match parse_num::<i32>(attrs, b"baseline") {
        None => None,
        Some(Some(v)) => Some(v),
        Some(None) => return None,
    };
    let caps = match attr_decoded(attrs, b"cap") {
        None => None,
        Some(Some(s)) => Some(caps_kind(&s)?),
        Some(None) => return None,
    };
    let lang = match attr_decoded(attrs, b"lang") {
        None => None,
        Some(Some(s)) => Some(s),
        Some(None) => return None,
    };
    let alt_lang = match attr_decoded(attrs, b"altLang") {
        None => None,
        Some(Some(s)) => Some(s),
        Some(None) => return None,
    };
    let residual = residual_attrs(
        attrs,
        &[
            b"sz" as &[u8],
            b"b",
            b"i",
            b"u",
            b"strike",
            b"spc",
            b"baseline",
            b"cap",
            b"lang",
            b"altLang",
        ],
    );
    Some(RunPropsAttrs {
        sz_centipt,
        bold,
        italic,
        underline,
        strike,
        tracking_centipt,
        baseline_pct1000,
        caps,
        lang,
        alt_lang,
        residual,
    })
}

/// Trial output of one `a:pPr` candidate's typed *attributes* (SPEC-01
/// §16 table; no children this slice — see [`ParaProps`]'s own doc
/// comment).
struct ParaPropsAttrs {
    align: Option<AlignKind>,
    level: Option<u8>,
    margin_l: Option<i64>,
    margin_r: Option<i64>,
    indent: Option<i64>,
    rtl: Option<bool>,
    def_tab_sz: Option<i64>,
    residual: Vec<RawAttr>,
}

/// Trial + typed attributes of `a:pPr`. Same "preserve authored value
/// beats a lossy guess" rule [`run_props_attr_fields`] follows: an
/// authored-but-unparseable typed attribute (an unrecognized `@algn`
/// value, a non-numeric `@lvl`/`@marL`/`@marR`/`@indent`/`@defTabSz`, a
/// non-boolean `@rtl`) fails the *whole* `a:pPr` back to its parent's bag
/// rather than silently dropping just that one attribute.
fn para_props_attr_fields(tree: &RawTree, node: usize) -> Option<ParaPropsAttrs> {
    let (attrs, _) = elem_parts(tree, node)?;
    let align = match attr_decoded(attrs, b"algn") {
        None => None,
        Some(Some(s)) => Some(align_kind(&s)?),
        Some(None) => return None,
    };
    let level = match parse_num::<u8>(attrs, b"lvl") {
        None => None,
        Some(Some(v)) => Some(v),
        Some(None) => return None,
    };
    let margin_l = match parse_num::<i64>(attrs, b"marL") {
        None => None,
        Some(Some(v)) => Some(v),
        Some(None) => return None,
    };
    let margin_r = match parse_num::<i64>(attrs, b"marR") {
        None => None,
        Some(Some(v)) => Some(v),
        Some(None) => return None,
    };
    let indent = match parse_num::<i64>(attrs, b"indent") {
        None => None,
        Some(Some(v)) => Some(v),
        Some(None) => return None,
    };
    let rtl = match parse_bool(attrs, b"rtl") {
        None => None,
        Some(Some(v)) => Some(v),
        Some(None) => return None,
    };
    let def_tab_sz = match parse_num::<i64>(attrs, b"defTabSz") {
        None => None,
        Some(Some(v)) => Some(v),
        Some(None) => return None,
    };
    let residual = residual_attrs(
        attrs,
        &[
            b"algn" as &[u8],
            b"lvl",
            b"marL",
            b"marR",
            b"indent",
            b"rtl",
            b"defTabSz",
        ],
    );
    Some(ParaPropsAttrs {
        align,
        level,
        margin_l,
        margin_r,
        indent,
        rtl,
        def_tab_sz,
        residual,
    })
}

/// Trial output of one `a:bodyPr` candidate's typed *attributes* (SPEC-01
/// §16 table; no children this slice — see [`BodyPr`]'s own doc comment).
struct BodyPrAttrs {
    inset_l: Option<i64>,
    inset_t: Option<i64>,
    inset_r: Option<i64>,
    inset_b: Option<i64>,
    anchor: Option<AnchorKind>,
    anchor_ctr: Option<bool>,
    wrap: Option<WrapKind>,
    vert: Option<VertKind>,
    num_col: Option<u8>,
    spc_col: Option<i64>,
    residual: Vec<RawAttr>,
}

/// Trial + typed attributes of `a:bodyPr`. Same "preserve authored value
/// beats a lossy guess" rule as every other typed element here: an
/// authored-but-unparseable typed attribute fails the *whole* `a:bodyPr`
/// back to its parent's bag rather than silently dropping just that one
/// attribute.
fn body_pr_attr_fields(tree: &RawTree, node: usize) -> Option<BodyPrAttrs> {
    let (attrs, _) = elem_parts(tree, node)?;
    let inset_l = match parse_num::<i64>(attrs, b"lIns") {
        None => None,
        Some(Some(v)) => Some(v),
        Some(None) => return None,
    };
    let inset_t = match parse_num::<i64>(attrs, b"tIns") {
        None => None,
        Some(Some(v)) => Some(v),
        Some(None) => return None,
    };
    let inset_r = match parse_num::<i64>(attrs, b"rIns") {
        None => None,
        Some(Some(v)) => Some(v),
        Some(None) => return None,
    };
    let inset_b = match parse_num::<i64>(attrs, b"bIns") {
        None => None,
        Some(Some(v)) => Some(v),
        Some(None) => return None,
    };
    let anchor = match attr_decoded(attrs, b"anchor") {
        None => None,
        Some(Some(s)) => Some(anchor_kind(&s)?),
        Some(None) => return None,
    };
    let anchor_ctr = match parse_bool(attrs, b"anchorCtr") {
        None => None,
        Some(Some(v)) => Some(v),
        Some(None) => return None,
    };
    let wrap = match attr_decoded(attrs, b"wrap") {
        None => None,
        Some(Some(s)) => Some(wrap_kind(&s)?),
        Some(None) => return None,
    };
    let vert = match attr_decoded(attrs, b"vert") {
        None => None,
        Some(Some(s)) => Some(vert_kind(&s)?),
        Some(None) => return None,
    };
    let num_col = match parse_num::<u8>(attrs, b"numCol") {
        None => None,
        Some(Some(v)) => Some(v),
        Some(None) => return None,
    };
    let spc_col = match parse_num::<i64>(attrs, b"spcCol") {
        None => None,
        Some(Some(v)) => Some(v),
        Some(None) => return None,
    };
    let residual = residual_attrs(
        attrs,
        &[
            b"lIns" as &[u8],
            b"tIns",
            b"rIns",
            b"bIns",
            b"anchor",
            b"anchorCtr",
            b"wrap",
            b"vert",
            b"numCol",
            b"spcCol",
        ],
    );
    Some(BodyPrAttrs {
        inset_l,
        inset_t,
        inset_r,
        inset_b,
        anchor,
        anchor_ctr,
        wrap,
        vert,
        num_col,
        spc_col,
        residual,
    })
}

// --------------------------------------------------------------- builders

fn build_xfrm(tree: &RawTree, ctx: &mut Ctx<'_>, at: ChildRef) -> Option<Xfrm> {
    let (rot_60kdeg, flip_h, flip_v, unknown_attrs) = xfrm_attr_fields(tree, at.node)?;
    let mut seen_off = false;
    let mut seen_ext = false;
    let mut seen_ch_off = false;
    let mut seen_ch_ext = false;
    let cap = {
        let ns = &ctx.ns;
        capture_children(tree, at.node, &mut |t, n| {
            let Some((Family::Dml, local)) = ns.elem_name(t, n) else {
                return false;
            };
            let (seen, ok) = match local {
                b"off" => (&mut seen_off, point_fields(t, n).is_some()),
                b"chOff" => (&mut seen_ch_off, point_fields(t, n).is_some()),
                b"ext" => (&mut seen_ext, size_fields(t, n).is_some()),
                b"chExt" => (&mut seen_ch_ext, size_fields(t, n).is_some()),
                _ => return false,
            };
            if *seen || !ok {
                return false;
            }
            *seen = true;
            true
        })
    };
    ctx.note_bag(&cap);
    let mut off = None;
    let mut ext = None;
    let mut ch_off = None;
    let mut ch_ext = None;
    for ct in &cap.typed {
        let leaf_at = child_ref(ct);
        match ctx.ns.elem_name(tree, ct.node) {
            Some((Family::Dml, b"off")) => {
                off = point_fields(tree, ct.node).map(|(x, y, ua)| PointEl {
                    x,
                    y,
                    unknown_attrs: ua,
                    at: leaf_at,
                });
            }
            Some((Family::Dml, b"chOff")) => {
                ch_off = point_fields(tree, ct.node).map(|(x, y, ua)| PointEl {
                    x,
                    y,
                    unknown_attrs: ua,
                    at: leaf_at,
                });
            }
            Some((Family::Dml, b"ext")) => {
                ext = size_fields(tree, ct.node).map(|(cx, cy, ua)| SizeEl {
                    cx,
                    cy,
                    unknown_attrs: ua,
                    at: leaf_at,
                });
            }
            Some((Family::Dml, b"chExt")) => {
                ch_ext = size_fields(tree, ct.node).map(|(cx, cy, ua)| SizeEl {
                    cx,
                    cy,
                    unknown_attrs: ua,
                    at: leaf_at,
                });
            }
            _ => {}
        }
    }
    Some(Xfrm {
        rot_60kdeg,
        flip_h,
        flip_v,
        off,
        ext,
        ch_off,
        ch_ext,
        unknown_attrs,
        unknown: cap.bag,
        at,
    })
}

/// `noFill`/`solidFill`/`gradFill`/`blipFill`/`pattFill`/`grpFill`'s local
/// name -> [`FillChoiceKind`] (ECMA-376 `EG_FillProperties`/
/// `EG_LineFillProperties`'s shared six-vs-five-way choice — see that
/// enum's own doc comment). Callers only ever invoke this against a local
/// name one of `is_fill_choice_name`'s own six arms already matched, so
/// the fallback arm is unreachable in practice — degrades to
/// [`FillChoiceKind::Group`] rather than panicking (REL-REQ-5), the same
/// defensive posture [`emit_run_props`]'s own "unreachable in this match
/// arm" comment already takes elsewhere in this crate.
fn fill_choice_kind(local: &[u8]) -> FillChoiceKind {
    match local {
        b"noFill" => FillChoiceKind::NoFill,
        b"solidFill" => FillChoiceKind::Solid,
        b"gradFill" => FillChoiceKind::Gradient,
        b"blipFill" => FillChoiceKind::Picture,
        b"pattFill" => FillChoiceKind::Pattern,
        _ => FillChoiceKind::Group,
    }
}

/// True for any of the six `EG_FillProperties` local names (five of which
/// -- everything but `blipFill` -- also cover `a:ln`'s own
/// `EG_LineFillProperties` choice, [`FillChoiceKind`]'s own doc comment).
/// `blipFill` is still matched here even under `a:ln` (never valid there
/// per ECMA, but recognized-and-rejected defensively rather than silently
/// misread as unknown content on malformed input — REL-REQ-5).
fn is_fill_choice_name(local: &[u8]) -> bool {
    matches!(
        local,
        b"noFill" | b"solidFill" | b"gradFill" | b"blipFill" | b"pattFill" | b"grpFill"
    )
}

/// Trial + typed attribute of `a:ln` (ECMA-376 §20.1.2.2.24
/// `CT_LineProperties`): `@w` alone -- see [`LnProps`]'s own doc comment
/// for why `@cap`/`@cmpd`/`@algn` stay unmodeled. Same "preserve authored
/// value beats a lossy guess" rule [`xfrm_attr_fields`]/
/// [`run_props_attr_fields`] already follow: an authored-but-unparseable
/// `@w` fails the *whole* `a:ln` back to `p:spPr`'s bag rather than
/// silently dropping just that one attribute.
fn ln_attr_fields(tree: &RawTree, node: usize) -> Option<(Option<i64>, Vec<RawAttr>)> {
    let (attrs, _) = elem_parts(tree, node)?;
    let w_emu = match parse_num::<i64>(attrs, b"w") {
        None => None,
        Some(Some(v)) => Some(v),
        Some(None) => return None,
    };
    Some((w_emu, residual_attrs(attrs, &[b"w" as &[u8]])))
}

/// Build `a:ln`: `@w` and its own nested fill choice ([`FillChoice`]) are
/// typed; everything else stays in [`LnProps::unknown`]/
/// [`LnProps::unknown_attrs`] -- see [`LnProps`]'s own doc comment.
fn build_ln(tree: &RawTree, ctx: &mut Ctx<'_>, at: ChildRef) -> Option<LnProps> {
    let (w_emu, unknown_attrs) = ln_attr_fields(tree, at.node)?;
    let mut seen_fill = false;
    let cap = {
        let ns = &ctx.ns;
        capture_children(tree, at.node, &mut |t, n| {
            let Some((Family::Dml, local)) = ns.elem_name(t, n) else {
                return false;
            };
            if seen_fill || local == b"blipFill" || !is_fill_choice_name(local) {
                return false;
            }
            seen_fill = true;
            true
        })
    };
    ctx.note_bag(&cap);
    let mut fill = None;
    for ct in &cap.typed {
        if let Some((Family::Dml, local)) = ctx.ns.elem_name(tree, ct.node) {
            fill = Some(FillChoice {
                kind: fill_choice_kind(local),
                at: child_ref(ct),
            });
        }
    }
    Some(LnProps {
        w_emu,
        fill,
        unknown_attrs,
        unknown: cap.bag,
        at,
    })
}

/// Build `p:spPr` / `p:grpSpPr`: `a:xfrm`, `p:spPr`'s own direct fill
/// choice, and `a:ln` are jointly typed (one [`capture_children`] pass,
/// same "several different child kinds captured together, one shared
/// ordinal space" shape [`build_run_props`]'s own `latin`/`ea`/`cs`/
/// `solidFill`/`highlight` capture already establishes) -- geometry
/// (`a:prstGeom`/`a:custGeom`) and effects are not in the P0 subset and
/// stay in the bag.
///
/// `allow_scene3d_rotation`: when true AND the typed `a:xfrm` has no
/// rotation of its own (`rot_60kdeg == 0` -- ECMA's own default, and this
/// crate's existing "absent authors the same as explicit zero" posture,
/// [`Xfrm::rot_60kdeg`]'s own doc comment), [`scene3d_camera_rot_60kdeg`]
/// gets one read-only peek at this same `p:spPr`'s own `a:scene3d` child
/// (never claimed out of [`SpPr::unknown`] -- see that function's own doc
/// comment) and, only for the narrow qualifying pattern it documents,
/// overwrites the freshly-built [`Xfrm::rot_60kdeg`] in place before it
/// ever leaves this function. **Precedence**: an already-nonzero
/// `a:xfrm@rot` always wins outright and this peek is skipped entirely --
/// `a:xfrm@rot` is the universal, unambiguous ECMA rotation mechanism
/// every downstream consumer already resolves correctly, so an explicit
/// authored value is never overridden by a derived approximation of a
/// niche substitute mechanism, even though the two are not expected to
/// coexist on any real shape this engine has seen. Callers building a
/// `p:grpSpPr` (groups) pass `false`: `a:scene3d` is defensively
/// out-of-scope there too (this substitution was only ever verified
/// against real `p:sp` shapes), and mutating a group's own rotation here
/// would additionally risk newly tripping
/// [`crate::edit::EditError::UngroupUnsupportedGroupTransform`] for a
/// group `set_shape_fill_and_reserialize`/friends never touched -- an
/// unrelated, surprising side effect a purely additive rendering-hint
/// change must never cause.
fn build_sppr(
    tree: &RawTree,
    ctx: &mut Ctx<'_>,
    at: ChildRef,
    allow_scene3d_rotation: bool,
) -> SpPr {
    let mut claimed = false;
    let cap = {
        let ns = &ctx.ns;
        capture_children(tree, at.node, &mut |t, n| {
            if claimed || !ns.is_elem(t, n, Family::Dml, b"xfrm") {
                return false;
            }
            if xfrm_attr_fields(t, n).is_some() {
                claimed = true;
                true
            } else {
                false
            }
        })
    };
    ctx.note_bag(&cap);
    if !claimed && find_child(tree, &ctx.ns, at.node, Family::Dml, b"xfrm").is_some() {
        // Element-scoped (`attr` has no `/@` leaf, `raw: ""`):
        // `xfrm_attr_fields` fails as a unit, so no single authored
        // scalar is identifiable as the culprit at this site.
        ctx.invalid_value(
            "a:xfrm",
            String::new(),
            InvalidValueHandling::ElementSkipped,
            format!(
                "{}: a:xfrm with unparseable typed attributes; preserved unknown",
                ctx.part
            ),
        );
    }
    let mut xfrm = None;
    for ct in &cap.typed {
        xfrm = build_xfrm(tree, ctx, child_ref(ct));
    }
    if allow_scene3d_rotation {
        if let Some(x) = xfrm.as_mut() {
            if x.rot_60kdeg == 0 {
                if let Some(derived) = scene3d_camera_rot_60kdeg(tree, &ctx.ns, at.node) {
                    x.rot_60kdeg = derived;
                }
            }
        }
    }
    let (attrs, _) = elem_parts(tree, at.node).unwrap_or((&[], &[]));
    SpPr {
        xfrm,
        unknown_attrs: attrs.to_vec(),
        unknown: cap.bag,
        at,
    }
}

/// Can a fill choice of this kind, sitting at this node, be REPLACED
/// without silently discarding authored detail?
///
/// **Why this exists at all.** The fill primitives refuse to overwrite a
/// fill they cannot read -- see
/// [`crate::edit::EditError::UnsupportedExistingFill`]. That rule is
/// right, and it had a cheap implementation while the only writable
/// fills were `a:noFill` and `a:solidFill`: anything else was by
/// definition unreadable. Once this crate can WRITE an `a:gradFill`, the
/// cheap version turns the rule into a trap -- a shape given a gradient
/// could never be given anything else, by this crate or by the viewer on
/// top of it, which is the same one-way corner `group_shapes`/
/// `ungroup_shapes` had to be dug out of.
///
/// So the question is no longer "which tag is it" but "could we have
/// written this": a gradient whose every element and attribute is one
/// [`crate::emit::render_gradient_fill_bytes`] itself emits holds nothing
/// this crate would lose. One carrying a scheme colour, a `a:tileRect`,
/// an `@flip`, a gamma hint or any other authored detail does, and is
/// refused exactly as before.
pub(crate) fn fill_choice_is_replaceable(
    tree: &RawTree,
    node: usize,
    kind: FillChoiceKind,
) -> bool {
    match kind {
        // Nothing to lose: an explicit "paint nothing", or a flat colour
        // this crate reads and rewrites wholesale.
        FillChoiceKind::NoFill | FillChoiceKind::Solid => true,
        FillChoiceKind::Gradient => gradient_is_recognized(tree, node),
        FillChoiceKind::Picture => picture_is_recognized(tree, node),
        // Not writable by this crate at all, so never replaceable by it.
        FillChoiceKind::Pattern | FillChoiceKind::Group => false,
    }
}

/// True when this `a:blipFill` is the plain stretched image this crate
/// writes, and nothing more.
///
/// The same whitelist posture as [`gradient_is_recognized`], for the
/// same reason — without it a picture fill would be a one-way door.
///
/// **What this rejects is worth naming**, because `a:blipFill` is where
/// the interesting image properties live: a `a:srcRect` crop, a
/// `a:tile` instead of `a:stretch`, and the whole `a:blip` effect list
/// (`a:duotone`, `a:alphaModFix`, `a:biLevel`, …). Each is authored
/// intent that replacing the fill in this crate's plainer vocabulary
/// would throw away, so each makes the answer `false`.
///
/// Note the `r:embed` the `a:blip` carries is deliberately NOT checked
/// against anything: whether it resolves is the package's business, and
/// a fill being replaced is about to stop referencing it either way.
fn picture_is_recognized(tree: &RawTree, node: usize) -> bool {
    let ns = NsIndex::build(tree);
    let Some((attrs, children)) = elem_parts(tree, node) else {
        return false;
    };
    // `@rotWithShape` and `@dpi` are the two CT_BlipFillProperties
    // attributes that carry no detail this crate would lose.
    if !attrs_within(attrs, &[b"rotWithShape", b"dpi"]) {
        return false;
    }

    let mut saw_blip = false;
    let mut saw_stretch = false;
    for &child in children {
        let Some((Family::Dml, local)) = ns.elem_name(tree, child) else {
            return false;
        };
        match local {
            b"blip" if !saw_blip => {
                saw_blip = true;
                let Some((blip_attrs, blip_children)) = elem_parts(tree, child) else {
                    return false;
                };
                // Any child here is an image effect.
                if !blip_children.is_empty()
                    || !attrs_within(blip_attrs, &[b"embed", b"link", b"cstate"])
                {
                    return false;
                }
            }
            b"stretch" if !saw_stretch => {
                saw_stretch = true;
                if !stretch_is_recognized(tree, &ns, child) {
                    return false;
                }
            }
            // `a:srcRect`, `a:tile`, a second `a:blip`, anything else.
            _ => return false,
        }
    }
    saw_blip && saw_stretch
}

/// `a:stretch`: at most the one empty `a:fillRect` this crate emits.
fn stretch_is_recognized(tree: &RawTree, ns: &NsIndex, node: usize) -> bool {
    let Some((attrs, children)) = elem_parts(tree, node) else {
        return false;
    };
    if !attrs.is_empty() || children.len() > 1 {
        return false;
    }
    match children.first() {
        None => true,
        Some(&rect) => {
            let Some((Family::Dml, b"fillRect")) = ns.elem_name(tree, rect) else {
                return false;
            };
            let Some((rect_attrs, rect_children)) = elem_parts(tree, rect) else {
                return false;
            };
            // Inset attributes on a:fillRect are a crop-to-fit, which
            // this crate neither writes nor preserves through a rewrite.
            rect_children.is_empty() && rect_attrs.is_empty()
        }
    }
}

/// True when every part of this `a:gradFill` is one this crate writes.
///
/// A whitelist, deliberately: an unknown attribute or an unexpected child
/// makes the answer `false`, so a gradient richer than this crate's own
/// vocabulary is preserved rather than flattened. See
/// [`fill_choice_is_replaceable`] for why that matters.
fn gradient_is_recognized(tree: &RawTree, node: usize) -> bool {
    let ns = NsIndex::build(tree);
    let Some((attrs, children)) = elem_parts(tree, node) else {
        return false;
    };
    if !attrs_within(attrs, &[b"rotWithShape"]) {
        return false;
    }

    let mut saw_stops = false;
    let mut saw_shape = false;
    for &child in children {
        let Some((Family::Dml, local)) = ns.elem_name(tree, child) else {
            return false;
        };
        match local {
            b"gsLst" if !saw_stops => {
                saw_stops = true;
                if !stop_list_is_recognized(tree, &ns, child) {
                    return false;
                }
            }
            // The `a:lin`/`a:path` choice, at most one of either.
            b"lin" if !saw_shape => {
                saw_shape = true;
                let Some((lin_attrs, lin_children)) = elem_parts(tree, child) else {
                    return false;
                };
                if !lin_children.is_empty() || !attrs_within(lin_attrs, &[b"ang", b"scaled"]) {
                    return false;
                }
            }
            b"path" if !saw_shape => {
                saw_shape = true;
                if !radial_path_is_recognized(tree, &ns, child) {
                    return false;
                }
            }
            // `a:tileRect`, a second shape element, a repeated `a:gsLst`,
            // or anything outside the DrawingML fill vocabulary.
            _ => return false,
        }
    }
    saw_stops && saw_shape
}

/// `a:gsLst`: nothing but `a:gs` stops, each `@pos` + one `a:srgbClr`.
fn stop_list_is_recognized(tree: &RawTree, ns: &NsIndex, node: usize) -> bool {
    let Some((attrs, children)) = elem_parts(tree, node) else {
        return false;
    };
    if !attrs.is_empty() || children.is_empty() {
        return false;
    }
    for &stop in children {
        let Some((Family::Dml, b"gs")) = ns.elem_name(tree, stop) else {
            return false;
        };
        let Some((stop_attrs, stop_children)) = elem_parts(tree, stop) else {
            return false;
        };
        if !attrs_within(stop_attrs, &[b"pos"]) || stop_children.len() != 1 {
            return false;
        }
        // Exactly one colour, and it must be the one kind this crate
        // writes -- a scheme colour here is authored intent that a
        // rewrite in sRGB would silently destroy.
        let colour = stop_children[0];
        let Some((Family::Dml, b"srgbClr")) = ns.elem_name(tree, colour) else {
            return false;
        };
        let Some((colour_attrs, colour_children)) = elem_parts(tree, colour) else {
            return false;
        };
        // A child here would be a modifier -- `a:alpha`, `a:lumMod`, … --
        // which this crate neither reads nor rewrites.
        if !colour_children.is_empty() || !attrs_within(colour_attrs, &[b"val"]) {
            return false;
        }
    }
    true
}

/// `a:path`: `@path` plus at most the one `a:fillToRect` this crate emits.
fn radial_path_is_recognized(tree: &RawTree, ns: &NsIndex, node: usize) -> bool {
    let Some((attrs, children)) = elem_parts(tree, node) else {
        return false;
    };
    if !attrs_within(attrs, &[b"path"]) || children.len() > 1 {
        return false;
    }
    match children.first() {
        None => true,
        Some(&rect) => {
            let Some((Family::Dml, b"fillToRect")) = ns.elem_name(tree, rect) else {
                return false;
            };
            let Some((rect_attrs, rect_children)) = elem_parts(tree, rect) else {
                return false;
            };
            rect_children.is_empty()
                && attrs_within(rect_attrs, &[b"l", b"t", b"r", b"b"])
        }
    }
}

/// An attribute or element name with any namespace prefix stripped.
///
/// A fourth private copy of a five-line helper that `crate::edit`,
/// `crate::rels` and `crate::content_types` each already keep their own
/// of -- the same "small fixed helper, independently duplicated per
/// module" posture those three state, rather than promoting it to a
/// shared home as a side effect of an unrelated feature.
fn attr_local_name(name: &[u8]) -> &[u8] {
    match name.iter().rposition(|&b| b == b':') {
        Some(colon) => name.get(colon + 1..).unwrap_or(b""),
        None => name,
    }
}

/// True when every attribute's LOCAL name is in `allowed`.
///
/// Namespace declarations are skipped: an `xmlns:a` on a nested element
/// is a serialization detail, not authored styling, and rewriting the
/// element reproduces the prefix from the document's own root anyway.
fn attrs_within(attrs: &[RawAttr], allowed: &[&[u8]]) -> bool {
    attrs.iter().all(|a| {
        let name = a.name.as_slice();
        if name == b"xmlns" || name.starts_with(b"xmlns:") {
            return true;
        }
        allowed.contains(&attr_local_name(name))
    })
}

/// **Not part of `lift_part`'s own permanent output** — a throwaway,
/// on-demand scan of one already-lifted `p:spPr`'s DIRECT children for
/// its own fill choice ([`FillChoice`]) and `a:ln` ([`LnProps`]),
/// `pub(crate)` for exactly two callers:
/// [`crate::edit::set_shape_fill_and_reserialize`]/
/// [`crate::edit::set_shape_line_and_reserialize`].
///
/// **Why this is a JIT scan, not two more [`SpPr`] fields the way
/// `a:xfrm`/[`Xfrm`] already is** — the design this crate's own
/// established idiom would suggest first, and the one this slice
/// originally shipped, until real-file render verification caught a
/// regression it caused (this crate's own "Iron discipline" step, doing
/// exactly the job it exists to do): [`capture_children`]'s partition is
/// binary — a child is typed XOR it lands in the parent's own
/// [`crate::tree::UnknownBag`], never both. Typing the fill choice/`a:ln`
/// on `p:spPr` permanently would therefore REMOVE them from
/// [`SpPr::unknown`] for every part this crate ever lifts, not just the
/// ones a write primitive touches — and `xenon_core::theme::resolve_shape_fill`
/// (plus its stroke-color/-width/-style siblings) independently scans
/// exactly that same bag, by element name, to resolve a shape's own direct
/// fill/line for RENDERING — a completely different, already-shipped
/// consumer with no reason to know this crate's own write-primitive work
/// was in flight. Promoting fill/`a:ln` out of the bag would silently
/// blind every one of those resolvers to real, already-authored
/// `a:solidFill`/`a:noFill`/`a:ln` content — not a compile error (every
/// affected function's own signature is unchanged, `&UnknownBag` in,
/// `Option<ResolvedColor>` out), a silent rendering regression, caught
/// only by actually rendering a real fixture before/after and looking
/// (`corpus/00_smoke/ascii-text.pptx`, the shape's own already-authored
/// `<a:noFill/>` simply never resolving to the new color at all). This
/// function instead reproduces the identical "which fill/`a:ln` is here"
/// answer [`build_sppr`]'s own (reverted) extension computed, entirely
/// out-of-band from the real lift — [`SpPr`]/[`SpPr::unknown`] stay
/// **exactly** as `build_sppr` (its own original, `a:xfrm`-only form)
/// always produced them, so every existing bag-scanning consumer keeps
/// working completely unchanged.
///
/// Reuses [`fill_choice_kind`]/[`is_fill_choice_name`]/[`build_ln`]
/// unchanged (they only ever needed a node index + a fresh [`NsIndex`]/
/// [`Ctx`], never anything [`build_sppr`]-specific) — only the CALL SITE
/// and the (deliberately unused) [`ChildRef::ordinal`] this function
/// stamps onto its own results differ: `0`, a well-defined but
/// meaningless filler (see [`FillChoice::at`]/[`LnProps::at`]'s own doc
/// comments) — nothing downstream of this function ever reads it, since
/// neither `p:spPr`'s own top-level splice nor `a:ln`'s own nested one
/// route back through [`crate::emit`]'s typed/[`xenon_xml::emit::emit_children`]
/// merge machinery for these two elements at all (see
/// [`crate::emit::emit_sp_pr_fill`]/[`crate::emit::emit_sp_pr_ln`]'s own
/// doc comments for the direct, position-based splice they use instead).
///
/// A throwaway [`Ctx`] (`part: ""`, a fresh [`NsIndex`], a discarded
/// diagnostics sink) backs the one nested [`build_ln`] call this function
/// may make — this is a WRITE-time utility, not a real lift, so there is
/// no real part name or diagnostics channel to thread through, and no
/// harm in discarding whatever [`build_ln`] would have reported (its own
/// `dup`/`seen`/`internal`/`breach` bookkeeping is meaningless here too:
/// nothing this function returns is an [`ObjectId`], and this scan never
/// runs across a whole part, only one `p:spPr`'s own direct children).
/// `shape_count`/`shapes_breach_diagnosed` (SPEC-14 `max_shapes`
/// bookkeeping, [`Ctx`]'s own doc comment) are equally inert here, seeded
/// at their real, zeroed `lift_part`-entry values: [`shape_liftable`], the
/// only function that ever reads or advances them, is never reached from
/// this scan (it walks `p:spTree`'s own shape candidates; this function
/// walks one already-identified `p:spPr`'s own direct children instead).
pub(crate) fn scan_sp_pr_fill_and_ln(
    tree: &RawTree,
    sp_pr_node: usize,
) -> (Option<FillChoice>, Option<LnProps>) {
    let ns = NsIndex::build(tree);
    let mut diags = Vec::new();
    let mut ctx = Ctx {
        part: "",
        ns,
        dup: BTreeMap::new(),
        seen: BTreeSet::new(),
        internal: None,
        breach: false,
        shape_count: 0,
        shapes_breach_diagnosed: false,
        diags: &mut diags,
    };
    let filler_at = |node: usize| ChildRef { ordinal: 0, node };

    let (_, children) = elem_parts(tree, sp_pr_node).unwrap_or((&[], &[]));
    let mut fill = None;
    let mut ln = None;
    for &child in children {
        if fill.is_none() {
            if let Some((Family::Dml, local)) = ctx.ns.elem_name(tree, child) {
                if is_fill_choice_name(local) {
                    fill = Some(FillChoice {
                        kind: fill_choice_kind(local),
                        at: filler_at(child),
                    });
                    continue;
                }
            }
        }
        if ln.is_none() && ctx.ns.is_elem(tree, child, Family::Dml, b"ln") {
            ln = build_ln(tree, &mut ctx, filler_at(child));
        }
    }
    (fill, ln)
}

/// **Not part of `lift_part`'s own permanent output** -- the identical
/// "throwaway, on-demand scan" idiom [`scan_sp_pr_fill_and_ln`]'s own doc
/// comment establishes in full, one `CT_ShapeProperties` slot further along
/// ECMA-376's own fixed sequence: `xfrm?, (custGeom|prstGeom)?,
/// EG_FillProperties?, ln?, EG_EffectProperties?, …` -- `EG_EffectProperties`
/// is `p:spPr`'s own two-way `a:effectLst` (`CT_EffectList`) vs. `a:effectDag`
/// (`CT_EffectContainer`) choice, the schema slot
/// [`crate::edit::set_shape_shadow_and_reserialize`] writes into. `pub(crate)`
/// for that one caller, plus [`crate::emit::emit_sp_pr_effect`] (re-running
/// this same scan, against the same immutable `tree`, purely to decide
/// splice placement -- deterministic and safe, the identical "call it twice"
/// posture [`scan_sp_pr_fill_and_ln`]'s own doc comment already justifies).
///
/// Identity-only, by construction, for BOTH children -- unlike
/// [`scan_sp_pr_fill_and_ln`]'s own `a:ln` half (which additionally builds a
/// [`LnProps`] one level deep via [`build_ln`]), this function never
/// descends into either match: `a:effectLst`'s own children (`a:outerShdw`
/// and up to seven further effect kinds, `CT_EffectList`'s own fixed
/// sequence) are never read back out by this crate at all --
/// [`crate::edit::set_shape_shadow_and_reserialize`] only ever WRITES a
/// whole fresh `a:effectLst` (exactly one `a:outerShdw`) or removes one
/// wholesale, the same "every call replaces the slot's entire content,
/// never a partial edit of whatever was there" posture
/// [`crate::edit::SlideBackgroundEdit`]'s own doc comment already commits
/// `p:bg` to, one schema level over -- so there is nothing to type-and-
/// return here beyond "which of the two choices is present, and at which
/// node". `a:effectDag`'s own node is returned for the identical reason
/// `a:gradFill`/`a:blipFill`/`a:pattFill`/`a:grpFill` are recognized (never
/// parsed) by [`is_fill_choice_name`]: so the write primitive can detect
/// and REJECT an existing choice it does not understand
/// ([`crate::edit::EditError::UnsupportedExistingEffect`]) rather than
/// silently destroy an effect-composition tree this crate has no model for
/// at all.
///
/// Returns `(effect_lst, effect_dag)` -- at most one of the two is ever
/// `Some` (`EG_EffectProperties` is an exclusive choice; a document
/// authoring both would be schema-invalid, and this scan does not attempt
/// to detect or repair that, the same "trust well-formed input, degrade
/// rather than validate schema-conformance beyond what this crate's own
/// writes depend on" posture every JIT scan in this module already takes).
/// `ChildRef::ordinal` is the same well-defined-but-meaningless `0` filler
/// [`FillChoice::at`]/[`LnProps::at`]'s own doc comments already establish
/// for this exact scan family -- nothing downstream ever reads it, since
/// neither match routes through [`xenon_xml::emit::emit_children`]'s
/// typed/bag merge at all ([`crate::emit::emit_sp_pr_effect`]'s own doc
/// comment).
pub(crate) fn scan_sp_pr_effect(
    tree: &RawTree,
    sp_pr_node: usize,
) -> (Option<ChildRef>, Option<ChildRef>) {
    let ns = NsIndex::build(tree);
    let filler_at = |node: usize| ChildRef { ordinal: 0, node };

    let (_, children) = elem_parts(tree, sp_pr_node).unwrap_or((&[], &[]));
    let mut effect_lst = None;
    let mut effect_dag = None;
    for &child in children {
        if effect_lst.is_none() && ns.is_elem(tree, child, Family::Dml, b"effectLst") {
            effect_lst = Some(filler_at(child));
            continue;
        }
        if effect_dag.is_none() && ns.is_elem(tree, child, Family::Dml, b"effectDag") {
            effect_dag = Some(filler_at(child));
        }
    }
    (effect_lst, effect_dag)
}

/// Build `a:rPr` (SPEC-01 §16): the typed attribute subset plus the
/// font-face/color/hyperlink children ([`hlink_click_fields`]'s own doc
/// comment for exactly which authored `a:hlinkClick` shapes join this set
/// vs. stay raw); everything else (`a:ln`, non-solid fill choices,
/// effects, underline/fill-of-underline, `a:sym`, an `a:hlinkClick` that
/// failed its own trial, `a:hlinkMouseOver`, `a:extLst`, out-of-subset
/// attributes) stays in the bag. `None` only if the attribute trial itself
/// now fails (deterministic over the same bytes — a genuine drift would be
/// a lift-time bug, same posture [`build_xfrm`] takes on its own
/// re-trial).
fn build_run_props(tree: &RawTree, ctx: &mut Ctx<'_>, at: ChildRef) -> Option<RunProps> {
    let fields = run_props_attr_fields(tree, at.node)?;
    let mut seen_latin = false;
    let mut seen_ea = false;
    let mut seen_cs = false;
    let mut seen_solid_fill = false;
    let mut seen_highlight = false;
    let mut seen_hlink_click = false;
    let cap = {
        let ns = &ctx.ns;
        capture_children(tree, at.node, &mut |t, n| {
            let Some((Family::Dml, local)) = ns.elem_name(t, n) else {
                return false;
            };
            let (seen, ok): (&mut bool, bool) = match local {
                b"latin" => (&mut seen_latin, font_face_fields(t, n).is_some()),
                b"ea" => (&mut seen_ea, font_face_fields(t, n).is_some()),
                b"cs" => (&mut seen_cs, font_face_fields(t, n).is_some()),
                b"solidFill" => (
                    &mut seen_solid_fill,
                    color_choice_fields(t, ns, n).is_some(),
                ),
                b"highlight" => (&mut seen_highlight, color_choice_fields(t, ns, n).is_some()),
                b"hlinkClick" => (
                    &mut seen_hlink_click,
                    hlink_click_fields(t, ns, n).is_some(),
                ),
                _ => return false,
            };
            if *seen || !ok {
                return false;
            }
            *seen = true;
            true
        })
    };
    ctx.note_bag(&cap);
    let mut latin = None;
    let mut ea = None;
    let mut cs = None;
    let mut color = None;
    let mut highlight = None;
    let mut hlink_click = None;
    for ct in &cap.typed {
        let leaf_at = child_ref(ct);
        match ctx.ns.elem_name(tree, ct.node) {
            Some((Family::Dml, b"latin")) => {
                latin = font_face_fields(tree, ct.node).map(|(typeface, ua)| FontFace {
                    typeface,
                    unknown_attrs: ua,
                    at: leaf_at,
                });
            }
            Some((Family::Dml, b"ea")) => {
                ea = font_face_fields(tree, ct.node).map(|(typeface, ua)| FontFace {
                    typeface,
                    unknown_attrs: ua,
                    at: leaf_at,
                });
            }
            Some((Family::Dml, b"cs")) => {
                cs = font_face_fields(tree, ct.node).map(|(typeface, ua)| FontFace {
                    typeface,
                    unknown_attrs: ua,
                    at: leaf_at,
                });
            }
            Some((Family::Dml, b"solidFill")) => {
                color = color_choice_fields(tree, &ctx.ns, ct.node)
                    .map(|value| ColorSpec { value, at: leaf_at });
            }
            Some((Family::Dml, b"highlight")) => {
                highlight = color_choice_fields(tree, &ctx.ns, ct.node)
                    .map(|value| ColorSpec { value, at: leaf_at });
            }
            Some((Family::Dml, b"hlinkClick")) => {
                hlink_click =
                    hlink_click_fields(tree, &ctx.ns, ct.node).map(|(r_id, ua)| HlinkClick {
                        r_id,
                        unknown_attrs: ua,
                        at: leaf_at,
                    });
            }
            _ => {}
        }
    }
    Some(RunProps {
        sz_centipt: fields.sz_centipt,
        bold: fields.bold,
        italic: fields.italic,
        underline: fields.underline,
        strike: fields.strike,
        tracking_centipt: fields.tracking_centipt,
        baseline_pct1000: fields.baseline_pct1000,
        caps: fields.caps,
        lang: fields.lang,
        alt_lang: fields.alt_lang,
        latin,
        ea,
        cs,
        color,
        highlight,
        hlink_click,
        unknown_attrs: fields.residual,
        unknown: cap.bag,
        at,
    })
}

/// Build `a:pPr` (SPEC-01 §16): the typed attribute subset plus the
/// spacing/bullet/tab-stop/color children (out-of-subset attributes stay
/// in the bag — see [`ParaProps`]'s own doc comment). `None` only if the
/// attribute trial itself now fails (deterministic over the same bytes,
/// same posture [`build_run_props`] takes on its own re-trial).
fn build_para_props(tree: &RawTree, ctx: &mut Ctx<'_>, at: ChildRef) -> Option<ParaProps> {
    let fields = para_props_attr_fields(tree, at.node)?;
    let mut seen_lnspc = false;
    let mut seen_spcbef = false;
    let mut seen_spcaft = false;
    let mut seen_bullet = false;
    let mut seen_busz = false;
    let mut seen_bufont = false;
    let mut seen_buclr = false;
    let mut seen_tablst = false;
    let cap = {
        let ns = &ctx.ns;
        capture_children(tree, at.node, &mut |t, n| {
            let Some((Family::Dml, local)) = ns.elem_name(t, n) else {
                return false;
            };
            let (seen, ok): (&mut bool, bool) = match local {
                b"lnSpc" => (&mut seen_lnspc, spacing_wrapper_value(t, ns, n).is_some()),
                b"spcBef" => (&mut seen_spcbef, spacing_wrapper_value(t, ns, n).is_some()),
                b"spcAft" => (&mut seen_spcaft, spacing_wrapper_value(t, ns, n).is_some()),
                b"buNone" | b"buChar" | b"buAutoNum" => {
                    (&mut seen_bullet, bullet_fields(t, ns, n).is_some())
                }
                b"buSzPct" | b"buSzPts" => (&mut seen_busz, leaf_val_i32(t, n).is_some()),
                b"buFont" => (&mut seen_bufont, bullet_font_fields(t, n).is_some()),
                b"buClr" => (&mut seen_buclr, color_choice_fields(t, ns, n).is_some()),
                b"tabLst" => (&mut seen_tablst, tab_lst_fields(t, ns, n).is_some()),
                _ => return false,
            };
            if *seen || !ok {
                return false;
            }
            *seen = true;
            true
        })
    };
    ctx.note_bag(&cap);
    let mut line_spacing = None;
    let mut space_before = None;
    let mut space_after = None;
    let mut bullet = None;
    let mut bullet_size = None;
    let mut bullet_font = None;
    let mut bullet_clr = None;
    let mut tab_lst = None;
    for ct in &cap.typed {
        let leaf_at = child_ref(ct);
        match ctx.ns.elem_name(tree, ct.node) {
            Some((Family::Dml, b"lnSpc")) => {
                line_spacing = spacing_wrapper_value(tree, &ctx.ns, ct.node)
                    .map(|value| SpacingSpec { value, at: leaf_at });
            }
            Some((Family::Dml, b"spcBef")) => {
                space_before = spacing_wrapper_value(tree, &ctx.ns, ct.node)
                    .map(|value| SpacingSpec { value, at: leaf_at });
            }
            Some((Family::Dml, b"spcAft")) => {
                space_after = spacing_wrapper_value(tree, &ctx.ns, ct.node)
                    .map(|value| SpacingSpec { value, at: leaf_at });
            }
            Some((Family::Dml, b"buNone" | b"buChar" | b"buAutoNum")) => {
                bullet = bullet_fields(tree, &ctx.ns, ct.node).map(|(kind, ua)| Bullet {
                    kind,
                    unknown_attrs: ua,
                    at: leaf_at,
                });
            }
            Some((Family::Dml, b"buSzPct")) => {
                bullet_size = leaf_val_i32(tree, ct.node).map(|v| BulletSize {
                    value: PctOrPts::Pct(v),
                    at: leaf_at,
                });
            }
            Some((Family::Dml, b"buSzPts")) => {
                bullet_size = leaf_val_i32(tree, ct.node).map(|v| BulletSize {
                    value: PctOrPts::Pts(v),
                    at: leaf_at,
                });
            }
            Some((Family::Dml, b"buFont")) => {
                bullet_font = bullet_font_fields(tree, ct.node).map(|(typeface, ua)| BulletFont {
                    typeface,
                    unknown_attrs: ua,
                    at: leaf_at,
                });
            }
            Some((Family::Dml, b"buClr")) => {
                bullet_clr = color_choice_fields(tree, &ctx.ns, ct.node)
                    .map(|value| ColorSpec { value, at: leaf_at });
            }
            Some((Family::Dml, b"tabLst")) => {
                tab_lst = tab_lst_fields(tree, &ctx.ns, ct.node)
                    .map(|stops| TabList { stops, at: leaf_at });
            }
            _ => {}
        }
    }
    Some(ParaProps {
        align: fields.align,
        level: fields.level,
        margin_l: fields.margin_l,
        margin_r: fields.margin_r,
        indent: fields.indent,
        rtl: fields.rtl,
        def_tab_sz: fields.def_tab_sz,
        line_spacing,
        space_before,
        space_after,
        bullet,
        bullet_size,
        bullet_font,
        bullet_clr,
        tab_lst,
        unknown_attrs: fields.residual,
        unknown: cap.bag,
        at,
    })
}

/// The paragraph's own `a:pPr` child, if any (always the first child per
/// the ECMA content model when present) — trial-only, no construction
/// (mirrors [`run_rpr_node`]'s own split).
fn para_ppr_node(tree: &RawTree, ns: &NsIndex, para: usize) -> Option<usize> {
    find_child(tree, ns, para, Family::Dml, b"pPr")
}

/// On-demand re-check: does `para` (an `a:p` node) have a genuine `a:pPr`
/// child element in the raw XML, independent of whether
/// [`build_para_props`]'s own attribute trial succeeded on it --
/// [`crate::edit::set_paragraph_alignment_and_reserialize`]'s own guard
/// against the exact ambiguity [`crate::tree::Paragraph::props`]'s own doc
/// comment states plainly: `None` there means EITHER "no `a:pPr` at all"
/// OR "`a:pPr` present but its typed attributes failed the trial,
/// preserved verbatim in [`crate::tree::Paragraph::unknown`]"
/// ([`build_paragraph`]'s own `ppr_ok` branch) -- the two need different
/// treatment on a fresh-insert path: the former is safe to synthesize a
/// brand-new `<a:pPr algn="..."/>` into, the latter is NOT, since the
/// source already has one, just not reachable through the typed field --
/// inserting a second would be schema-invalid duplicate `a:pPr` output.
/// A throwaway [`NsIndex`] rebuild, the same on-demand-scan-at-edit-time
/// posture [`scan_sp_pr_fill_and_ln`]'s own doc comment already
/// establishes for the identical "an existing model field can't tell me
/// this" shape, one level up (`p:spPr`'s fill/line).
pub(crate) fn paragraph_has_ppr_element(tree: &RawTree, para_node: usize) -> bool {
    let ns = NsIndex::build(tree);
    para_ppr_node(tree, &ns, para_node).is_some()
}

// ---------------------------------------- line-spacing / tab-stops JIT scans
//
// Own separate block (own cluster, own lines) -- avoids editing
// `paragraph_has_ppr_element`/`scan_rpr_has_hlink_click` above while several
// other clusters extend this same file concurrently. Both functions mirror
// [`scan_rpr_has_hlink_click`]'s own "write-time JIT existence check" idiom
// one level down (`a:pPr`'s own direct children, not `a:rPr`'s) for
// `crate::edit::set_paragraph_line_spacing_and_reserialize`/
// `set_paragraph_tab_stops_and_reserialize`: true when `ppr_node`'s own
// direct children include a namespace-resolved `a:lnSpc`/`a:tabLst`,
// regardless of whether [`build_para_props`]'s own trial actually typed it
// into [`crate::tree::ParaProps::line_spacing`]/`tab_lst` (a malformed
// `a:lnSpc`/`a:tabLst` -- [`spacing_wrapper_value`]/[`tab_lst_fields`]'s own
// doc comments -- fails that ONE child's own trial without failing the
// whole `a:pPr`, and stays in [`crate::tree::ParaProps::unknown`] instead,
// same "one bad child fails only itself, preserved in the parent's own bag"
// shape [`build_para_props`]'s own capture loop already established for
// every other spacing/bullet/tab-stop slot). Each write primitive's own
// guard against silently inserting a SECOND, schema-invalid `a:lnSpc`/
// `a:tabLst` alongside one already present but untyped mirrors
// [`crate::edit::set_run_hyperlink_and_reserialize`]'s own
// `EditError::UnsupportedExistingHyperlink` guard one tree level up.
pub(crate) fn scan_ppr_has_lnspc(tree: &RawTree, ppr_node: usize) -> bool {
    let ns = NsIndex::build(tree);
    find_child(tree, &ns, ppr_node, Family::Dml, b"lnSpc").is_some()
}

pub(crate) fn scan_ppr_has_tab_lst(tree: &RawTree, ppr_node: usize) -> bool {
    let ns = NsIndex::build(tree);
    find_child(tree, &ns, ppr_node, Family::Dml, b"tabLst").is_some()
}

/// Build `a:bodyPr` (SPEC-01 §16): the typed attribute subset plus the
/// autofit child (`a:prstTxWarp`, out-of-subset attributes, stay in the
/// bag — see [`BodyPr`]'s own doc comment).
fn build_body_pr(tree: &RawTree, ctx: &mut Ctx<'_>, at: ChildRef) -> Option<BodyPr> {
    let fields = body_pr_attr_fields(tree, at.node)?;
    let mut seen_autofit = false;
    let cap = {
        let ns = &ctx.ns;
        capture_children(tree, at.node, &mut |t, n| {
            let Some((Family::Dml, local)) = ns.elem_name(t, n) else {
                return false;
            };
            if !matches!(local, b"noAutofit" | b"spAutoFit" | b"normAutofit") {
                return false;
            }
            let ok = autofit_fields(t, ns, n).is_some();
            if seen_autofit || !ok {
                return false;
            }
            seen_autofit = true;
            true
        })
    };
    ctx.note_bag(&cap);
    let mut autofit = None;
    for ct in &cap.typed {
        if let Some(kind) = autofit_fields(tree, &ctx.ns, ct.node) {
            autofit = Some(Autofit {
                kind,
                at: child_ref(ct),
            });
        }
    }
    Some(BodyPr {
        inset_l: fields.inset_l,
        inset_t: fields.inset_t,
        inset_r: fields.inset_r,
        inset_b: fields.inset_b,
        anchor: fields.anchor,
        anchor_ctr: fields.anchor_ctr,
        wrap: fields.wrap,
        vert: fields.vert,
        num_col: fields.num_col,
        spc_col: fields.spc_col,
        autofit,
        unknown_attrs: fields.residual,
        unknown: cap.bag,
        at,
    })
}

/// The text body's own `a:bodyPr` child, if any (always the first child
/// per the ECMA content model when present) — trial-only, no
/// construction.
fn txbody_bodypr_node(tree: &RawTree, ns: &NsIndex, body: usize) -> Option<usize> {
    find_child(tree, ns, body, Family::Dml, b"bodyPr")
}

/// The run's own `a:rPr` child, if any (`a:r`/`a:br`/`a:fld` all allow
/// one, always the first child per the ECMA content model) — trial-only,
/// no construction (mirrors [`cnvpr_id_parses`]'s split from
/// [`mine_cnvpr`]: the predicate needs a yes/no answer before capture
/// commits to anything).
fn run_rpr_node(tree: &RawTree, ns: &NsIndex, run: usize) -> Option<usize> {
    find_child(tree, ns, run, Family::Dml, b"rPr")
}

fn build_run(tree: &RawTree, ctx: &mut Ctx<'_>, at: ChildRef) -> Option<Run> {
    let (kind, text, t_node) = run_fields(tree, &ctx.ns, at.node)?;
    let rpr_node = run_rpr_node(tree, &ctx.ns, at.node);
    let rpr_ok = rpr_node.is_some_and(|n| run_props_attr_fields(tree, n).is_some());
    if rpr_node.is_some() && !rpr_ok {
        // Element-scoped, same reasoning as the `a:xfrm` site above.
        ctx.invalid_value(
            "a:rPr",
            String::new(),
            InvalidValueHandling::ElementSkipped,
            format!(
                "{}: a:rPr with unparseable typed attributes; preserved unknown",
                ctx.part
            ),
        );
    }
    let mut claimed_t = false;
    let mut claimed_rpr = false;
    let cap = capture_children(tree, at.node, &mut |_, n| {
        if !claimed_t && Some(n) == t_node {
            claimed_t = true;
            return true;
        }
        if rpr_ok && !claimed_rpr && Some(n) == rpr_node {
            claimed_rpr = true;
            return true;
        }
        false
    });
    ctx.note_bag(&cap);
    let t = cap
        .typed
        .iter()
        .find(|ct| Some(ct.node) == t_node)
        .map(child_ref);
    let r_pr = cap
        .typed
        .iter()
        .find(|ct| Some(ct.node) == rpr_node)
        .and_then(|ct| build_run_props(tree, ctx, child_ref(ct)));
    let (attrs, _) = elem_parts(tree, at.node)?;
    let typed_attrs: &[&[u8]] = if matches!(kind, RunKind::Field { .. }) {
        &[b"id" as &[u8], b"type"]
    } else {
        &[]
    };
    Some(Run {
        kind,
        text,
        t,
        r_pr,
        unknown_attrs: residual_attrs(attrs, typed_attrs),
        unknown: cap.bag,
        at,
    })
}

fn build_paragraph(tree: &RawTree, ctx: &mut Ctx<'_>, at: ChildRef) -> Paragraph {
    let ppr_node = para_ppr_node(tree, &ctx.ns, at.node);
    let ppr_ok = ppr_node.is_some_and(|n| para_props_attr_fields(tree, n).is_some());
    if ppr_node.is_some() && !ppr_ok {
        // Element-scoped, same reasoning as the `a:xfrm` site above.
        ctx.invalid_value(
            "a:pPr",
            String::new(),
            InvalidValueHandling::ElementSkipped,
            format!(
                "{}: a:pPr with unparseable typed attributes; preserved unknown",
                ctx.part
            ),
        );
    }
    let mut claimed_ppr = false;
    let cap = {
        let ns = &ctx.ns;
        capture_children(tree, at.node, &mut |t, n| {
            if ppr_ok && !claimed_ppr && Some(n) == ppr_node {
                claimed_ppr = true;
                return true;
            }
            run_fields(t, ns, n).is_some()
        })
    };
    ctx.note_bag(&cap);
    // Run *candidates* that failed their trial are anomalies (a plain
    // unknown paragraph child is not); `a:pPr` is counted separately since
    // it is not a run candidate at all.
    let (_, children) = elem_parts(tree, at.node).unwrap_or((&[], &[]));
    let candidates = children
        .iter()
        .filter(|&&c| {
            matches!(
                ctx.ns.elem_name(tree, c),
                Some((Family::Dml, b"r" | b"br" | b"fld"))
            )
        })
        .count();
    let typed_runs = cap
        .typed
        .iter()
        .filter(|ct| {
            matches!(
                ctx.ns.elem_name(tree, ct.node),
                Some((Family::Dml, b"r" | b"br" | b"fld"))
            )
        })
        .count();
    if candidates != typed_runs {
        // Element-scoped; `attr` names the run-candidate alternation
        // because this count comparison cannot know *which* of the
        // paragraph's run children failed its lift trial, only that at
        // least one did.
        ctx.invalid_value(
            "a:r|a:br|a:fld",
            String::new(),
            InvalidValueHandling::ElementSkipped,
            format!(
                "{}: run with no loss-free lift (structured a:t or unusable a:fld); \
                 preserved unknown",
                ctx.part
            ),
        );
    }
    let props = cap
        .typed
        .iter()
        .find(|ct| Some(ct.node) == ppr_node)
        .and_then(|ct| build_para_props(tree, ctx, child_ref(ct)));
    let mut runs = Vec::with_capacity(typed_runs);
    for ct in &cap.typed {
        if Some(ct.node) == ppr_node {
            continue;
        }
        if let Some(run) = build_run(tree, ctx, child_ref(ct)) {
            runs.push(run);
        }
    }
    let (attrs, _) = elem_parts(tree, at.node).unwrap_or((&[], &[]));
    Paragraph {
        props,
        runs,
        unknown_attrs: attrs.to_vec(),
        unknown: cap.bag,
        at,
    }
}

fn build_txbody(tree: &RawTree, ctx: &mut Ctx<'_>, at: ChildRef) -> TextBody {
    let bodypr_node = txbody_bodypr_node(tree, &ctx.ns, at.node);
    let bodypr_ok = bodypr_node.is_some_and(|n| body_pr_attr_fields(tree, n).is_some());
    if bodypr_node.is_some() && !bodypr_ok {
        // Element-scoped, same reasoning as the `a:xfrm` site above.
        ctx.invalid_value(
            "a:bodyPr",
            String::new(),
            InvalidValueHandling::ElementSkipped,
            format!(
                "{}: a:bodyPr with unparseable typed attributes; preserved unknown",
                ctx.part
            ),
        );
    }
    let mut claimed_bodypr = false;
    let cap = {
        let ns = &ctx.ns;
        capture_children(tree, at.node, &mut |t, n| {
            if bodypr_ok && !claimed_bodypr && Some(n) == bodypr_node {
                claimed_bodypr = true;
                return true;
            }
            ns.is_elem(t, n, Family::Dml, b"p")
        })
    };
    ctx.note_bag(&cap);
    let body_pr = cap
        .typed
        .iter()
        .find(|ct| Some(ct.node) == bodypr_node)
        .and_then(|ct| build_body_pr(tree, ctx, child_ref(ct)))
        .map(Box::new);
    let mut paragraphs = Vec::new();
    for ct in &cap.typed {
        if Some(ct.node) == bodypr_node {
            continue;
        }
        paragraphs.push(build_paragraph(tree, ctx, child_ref(ct)));
    }
    let (attrs, _) = elem_parts(tree, at.node).unwrap_or((&[], &[]));
    TextBody {
        body_pr,
        paragraphs,
        unknown_attrs: attrs.to_vec(),
        unknown: cap.bag,
        at,
    }
}

fn build_sp(tree: &RawTree, ctx: &mut Ctx<'_>, at: ChildRef) -> Option<Shape> {
    let (cnvpr_id, name, nv) = mine_cnvpr(tree, ctx, at.node, b"nvSpPr")?;
    let id = ctx.alloc_id(cnvpr_id);
    let ph = mine_ph(tree, ctx, nv);
    let mut saw_sppr = false;
    let mut saw_body = false;
    let cap = {
        let ns = &ctx.ns;
        capture_children(tree, at.node, &mut |t, n| match ns.elem_name(t, n) {
            Some((Family::Pml, b"spPr")) if !saw_sppr => {
                saw_sppr = true;
                true
            }
            Some((Family::Pml, b"txBody")) if !saw_body => {
                saw_body = true;
                true
            }
            _ => false,
        })
    };
    ctx.note_bag(&cap);
    let mut sp_pr = None;
    let mut body = None;
    for ct in &cap.typed {
        match ctx.ns.elem_name(tree, ct.node) {
            Some((Family::Pml, b"spPr")) => {
                sp_pr = Some(build_sppr(tree, ctx, child_ref(ct), true))
            }
            Some((Family::Pml, b"txBody")) => body = Some(build_txbody(tree, ctx, child_ref(ct))),
            _ => {}
        }
    }
    let (attrs, _) = elem_parts(tree, at.node)?;
    Some(Shape {
        id,
        cnvpr_id,
        name,
        ph,
        sp_pr,
        body,
        unknown_attrs: attrs.to_vec(),
        unknown: cap.bag,
        at,
    })
}

fn build_pic(tree: &RawTree, ctx: &mut Ctx<'_>, at: ChildRef) -> Option<Picture> {
    let (cnvpr_id, name, nv) = mine_cnvpr(tree, ctx, at.node, b"nvPicPr")?;
    let id = ctx.alloc_id(cnvpr_id);
    let ph = mine_ph(tree, ctx, nv);
    let (image_rel, image_link) = mine_blip_rels(tree, ctx, at.node);
    if image_rel.is_none() {
        // The lift table marks r:embed required; its absence is an
        // anomaly worth a diagnostic (the picture still lifts, framed --
        // `image_rel: None` is the modeled default the record's
        // `attribute_ignored_default_used` handling names; `raw: ""`
        // because the attribute is absent, not malformed).
        ctx.invalid_value(
            "a:blip/@r:embed",
            String::new(),
            InvalidValueHandling::AttributeIgnoredDefaultUsed,
            format!(
                "{}: p:pic without a:blip@r:embed (required by the lift table)",
                ctx.part
            ),
        );
    }
    let mut saw_sppr = false;
    let cap = {
        let ns = &ctx.ns;
        capture_children(tree, at.node, &mut |t, n| {
            if saw_sppr || !ns.is_elem(t, n, Family::Pml, b"spPr") {
                return false;
            }
            saw_sppr = true;
            true
        })
    };
    ctx.note_bag(&cap);
    let mut sp_pr = None;
    for ct in &cap.typed {
        sp_pr = Some(build_sppr(tree, ctx, child_ref(ct), true));
    }
    let src_rect = mine_src_rect(tree, ctx, at.node);
    let grayscale = mine_blip_grayscl(tree, ctx, at.node);
    let (attrs, _) = elem_parts(tree, at.node)?;
    Some(Picture {
        id,
        cnvpr_id,
        name,
        ph,
        image_rel,
        image_link,
        src_rect,
        grayscale,
        sp_pr,
        unknown_attrs: attrs.to_vec(),
        unknown: cap.bag,
        at,
    })
}

/// `p:cxnSp` — built into a plain [`Shape`], never a dedicated struct
/// (see [`ShapeNode::Connector`]'s own doc comment for why that reuse is
/// a literal transcription of SPEC-01 §17, not this function's own
/// shortcut). Mirrors [`build_pic`]'s shape exactly (mine `cNvPr`/`p:ph`
/// from the nv-wrapper, capture only `p:spPr`), **not** [`build_sp`]'s: a
/// real `p:cxnSp` has no `p:txBody` child at all (ECMA `CT_Connector`
/// carries none), so this never even looks for one — `body` is always
/// `None` on the result, same as if `build_sp`'s own `saw_body` flag could
/// simply never trip. `p:nvCxnSpPr/p:cNvCxnSpPr`'s own `a:stCxn`/`a:endCxn`
/// connection-site anchors have no typed representation (no SPEC-01 field-
/// table row names them) and stay bag-preserved wholesale inside the
/// result's own `unknown` — mined by nothing, same as every other
/// out-of-subset nv-wrapper child.
fn build_cxn(tree: &RawTree, ctx: &mut Ctx<'_>, at: ChildRef) -> Option<Shape> {
    let (cnvpr_id, name, nv) = mine_cnvpr(tree, ctx, at.node, b"nvCxnSpPr")?;
    let id = ctx.alloc_id(cnvpr_id);
    let ph = mine_ph(tree, ctx, nv);
    let mut saw_sppr = false;
    let cap = {
        let ns = &ctx.ns;
        capture_children(tree, at.node, &mut |t, n| {
            if saw_sppr || !ns.is_elem(t, n, Family::Pml, b"spPr") {
                return false;
            }
            saw_sppr = true;
            true
        })
    };
    ctx.note_bag(&cap);
    let mut sp_pr = None;
    for ct in &cap.typed {
        sp_pr = Some(build_sppr(tree, ctx, child_ref(ct), true));
    }
    let (attrs, _) = elem_parts(tree, at.node)?;
    Some(Shape {
        id,
        cnvpr_id,
        name,
        ph,
        sp_pr,
        body: None,
        unknown_attrs: attrs.to_vec(),
        unknown: cap.bag,
        at,
    })
}

/// `p:graphicFrame` — see [`crate::tree::GraphicFrame`]'s own doc comment
/// for why this is its own dedicated struct rather than a [`Shape`] reuse
/// (no `p:spPr`/`p:txBody` at all). Captures only its own direct `p:xfrm`
/// as typed — [`build_xfrm`] is namespace-agnostic about *its own*
/// element (it only checks the standard xfrm attrs/children), so the
/// `p:`-namespaced wrapper here works identically to `p:spPr`'s nested
/// `a:xfrm` in [`build_sppr`], which this mirrors attr-for-attr.
/// `p:nvGraphicFramePr` and `a:graphic` both stay bag-preserved wholesale;
/// [`mine_graphic_uri`] mines the `uri` separately, the same "mined copy,
/// bag keeps the bytes" posture as [`mine_blip_rels`]. [`mine_table`]
/// additionally mines a table's own grid/cell-text content the identical
/// way — see that function's own doc comment and
/// [`crate::tree::GraphicFrame::table`]'s for the full scope statement;
/// `None` for any non-table frame (the common case) is deliberately not
/// diagnosed as an anomaly, unlike a missing `graphic_ref.uri` above —
/// "not a table" is the expected shape for a chart/SmartArt/OLE frame, not
/// a malformed one.
fn build_graphic_frame(tree: &RawTree, ctx: &mut Ctx<'_>, at: ChildRef) -> Option<GraphicFrame> {
    let (cnvpr_id, name, nv) = mine_cnvpr(tree, ctx, at.node, b"nvGraphicFramePr")?;
    let id = ctx.alloc_id(cnvpr_id);
    let ph = mine_ph(tree, ctx, nv);
    let graphic_ref = match mine_graphic_uri(tree, ctx, at.node) {
        Some(uri) => Some(GraphicRef { uri }),
        None => {
            // `graphic_ref: None` is the modeled default; `raw: ""`
            // because the trial (`mine_graphic_uri`) conflates absent,
            // undecodable, and structurally missing ancestors -- no
            // single authored value is recoverable here.
            ctx.invalid_value(
                "a:graphic/a:graphicData/@uri",
                String::new(),
                InvalidValueHandling::AttributeIgnoredDefaultUsed,
                format!(
                    "{}: p:graphicFrame without a parseable a:graphic/a:graphicData@uri \
                     (required by the lift table)",
                    ctx.part
                ),
            );
            None
        }
    };
    let table = mine_table(tree, ctx, at.node);
    let ole_spid = mine_ole_spid(tree, ctx, at.node);
    let mut claimed = false;
    let cap = {
        let ns = &ctx.ns;
        capture_children(tree, at.node, &mut |t, n| {
            if claimed || !ns.is_elem(t, n, Family::Pml, b"xfrm") {
                return false;
            }
            if xfrm_attr_fields(t, n).is_some() {
                claimed = true;
                true
            } else {
                false
            }
        })
    };
    ctx.note_bag(&cap);
    if !claimed && find_child(tree, &ctx.ns, at.node, Family::Pml, b"xfrm").is_some() {
        // Element-scoped, same reasoning as the `a:xfrm` site above.
        ctx.invalid_value(
            "p:graphicFrame/p:xfrm",
            String::new(),
            InvalidValueHandling::ElementSkipped,
            format!(
                "{}: p:graphicFrame/p:xfrm with unparseable typed attributes; preserved unknown",
                ctx.part
            ),
        );
    }
    let mut xfrm = None;
    for ct in &cap.typed {
        xfrm = build_xfrm(tree, ctx, child_ref(ct));
    }
    let (attrs, _) = elem_parts(tree, at.node)?;
    Some(GraphicFrame {
        id,
        cnvpr_id,
        name,
        ph,
        xfrm,
        graphic_ref,
        table,
        ole_spid,
        unknown_attrs: attrs.to_vec(),
        unknown: cap.bag,
        at,
    })
}

fn build_grp(tree: &RawTree, ctx: &mut Ctx<'_>, at: ChildRef, depth: u32) -> Option<GroupShape> {
    let (cnvpr_id, name, _nv) = mine_cnvpr(tree, ctx, at.node, b"nvGrpSpPr")?;
    let id = ctx.alloc_id(cnvpr_id);
    let mut saw_grppr = false;
    let cap = capture_children(tree, at.node, &mut |t, n| {
        if !saw_grppr && ctx.ns.is_elem(t, n, Family::Pml, b"grpSpPr") {
            saw_grppr = true;
            return true;
        }
        shape_liftable(t, ctx, n, depth + 1)
    });
    ctx.note_bag(&cap);
    let mut grp_sp_pr = None;
    let mut children = Vec::new();
    for ct in &cap.typed {
        let child_at = child_ref(ct);
        if ctx.ns.is_elem(tree, ct.node, Family::Pml, b"grpSpPr") {
            grp_sp_pr = Some(build_sppr(tree, ctx, child_at, false));
        } else if let Some(node) = build_shape_node(tree, ctx, child_at, depth + 1) {
            children.push(node);
        }
    }
    let (attrs, _) = elem_parts(tree, at.node)?;
    Some(GroupShape {
        id,
        cnvpr_id,
        name,
        grp_sp_pr,
        children,
        unknown_attrs: attrs.to_vec(),
        unknown: cap.bag,
        at,
    })
}

/// Construct one accepted shape candidate (post-capture, ordinal known).
/// Deterministic over the same bytes as the trial, so in practice total;
/// a `None` (impossible drift) simply leaves the candidate unmodeled.
fn build_shape_node(
    tree: &RawTree,
    ctx: &mut Ctx<'_>,
    at: ChildRef,
    depth: u32,
) -> Option<ShapeNode> {
    let (family, local) = ctx.ns.elem_name(tree, at.node)?;
    if family != Family::Pml {
        return None;
    }
    match local {
        b"sp" => build_sp(tree, ctx, at).map(ShapeNode::Shape),
        b"pic" => build_pic(tree, ctx, at).map(ShapeNode::Picture),
        b"grpSp" => build_grp(tree, ctx, at, depth).map(ShapeNode::Group),
        b"cxnSp" => build_cxn(tree, ctx, at).map(ShapeNode::Connector),
        b"graphicFrame" => build_graphic_frame(tree, ctx, at).map(ShapeNode::GraphicFrame),
        _ => None,
    }
}

// -------------------------------------------------------------- top level

/// Lift one part's P0 shape tree (see the module docs for the contract).
///
/// Returns `Ok(None)` for parts that are not shape-bearing (no
/// `cSld/spTree` spine) and for parts whose lift hit the DM-REQ-19 bag
/// ceiling (diagnosed `resource-limit`; the part's bytes stay
/// authoritative). Diagnostics accumulate into `diags` in processing
/// order. The only `Err` is the detected-impossible class
/// ([`LiftError::Internal`]).
pub fn lift_part(
    tree: &RawTree,
    part_name: &str,
    diags: &mut Vec<Diagnostic>,
) -> Result<Option<LiftedPart>, LiftError> {
    let ns = NsIndex::build(tree);
    let root = tree.root_index();
    let Some(csld) = find_child(tree, &ns, root, Family::Pml, b"cSld") else {
        return Ok(None);
    };
    let Some(sp_tree) = find_child(tree, &ns, csld, Family::Pml, b"spTree") else {
        return Ok(None);
    };
    // p:bg (CT_Background), when authored, is p:cSld's own other typed
    // child besides p:spTree -- see LiftedPart::bg's own doc comment.
    // Looked up here, ahead of the csld-level capture below, so its node
    // index (if any) is available to the capture predicate.
    let bg_node = find_child(tree, &ns, csld, Family::Pml, b"bg");

    let mut ctx = Ctx {
        part: part_name,
        ns,
        dup: BTreeMap::new(),
        seen: BTreeSet::new(),
        internal: None,
        breach: false,
        shape_count: 0,
        shapes_breach_diagnosed: false,
        diags,
    };

    // Root level: p:cSld is the single typed child (first occurrence —
    // node-index equality is inherently first-only).
    let root_cap = capture_children(tree, root, &mut |_, n| n == csld);
    ctx.note_bag(&root_cap);
    // cSld level: p:spTree and (when present) p:bg are the typed
    // children -- ECMA orders p:bg strictly before p:spTree
    // (CT_CommonSlideData's fixed sequence), so document order alone
    // gives p:bg ordinal 0 and p:spTree ordinal 1 whenever both are
    // present; when p:bg is absent this predicate is exactly the
    // pre-existing single-typed-child capture (`Some(n) == bg_node` is
    // never true when `bg_node` is `None`).
    let csld_cap = capture_children(tree, csld, &mut |_, n| n == sp_tree || Some(n) == bg_node);
    ctx.note_bag(&csld_cap);

    // spTree level: shape candidates at depth 1.
    let st_cap = capture_children(tree, sp_tree, &mut |t, n| shape_liftable(t, &mut ctx, n, 1));
    ctx.note_bag(&st_cap);
    let mut shapes = Vec::with_capacity(st_cap.typed.len());
    for ct in &st_cap.typed {
        // DM-REQ-19: "Breach ⇒ stop lifting that part" is an early-exit
        // requirement, not just an eventual-discard one. `ctx.breach` can
        // flip mid-walk (`note_bag` fires from deep inside a single
        // shape's own build, e.g. an oversized `UnknownBag` on its first
        // paragraph), and once it has, every remaining top-level shape in
        // `shapes` is dead work: the whole part is discarded below
        // regardless of what else gets built. Checking here, before
        // sinking cost into the next candidate, is what turns that
        // eventual discard into an actual short-circuit; the outcome for
        // both a clean part (this check never trips) and a breaching part
        // (still whole-part-opaque, still exactly one `ResourceLimit`
        // diagnostic below) is unchanged -- only how much work happens
        // first.
        if ctx.breach {
            break;
        }
        if let Some(node) = build_shape_node(tree, &mut ctx, child_ref(ct), 1) {
            shapes.push(node);
        }
    }

    if let Some(detail) = ctx.internal {
        return Err(LiftError::Internal { detail });
    }
    if ctx.breach {
        ctx.diags.push(Diagnostic::ResourceLimit {
            part: part_name.to_string(),
            detail: format!(
                "UnknownBag entries per object exceed {MAX_BAG_ENTRIES_PER_OBJECT}; \
                 part kept opaque"
            ),
        });
        return Ok(None);
    }

    check_duplicate_placeholder_idx(part_name, &shapes, ctx.diags);

    let csld_ref = root_cap.typed.first().map(child_ref).unwrap_or(ChildRef {
        ordinal: 0,
        node: csld,
    });
    // Found by NODE, not `.first()`: as of p:bg joining this level's own
    // typed set above, p:spTree is no longer necessarily the first typed
    // child captured (p:bg, when present, sorts first in document order,
    // per ECMA's own CT_CommonSlideData sequence) -- `.first()` would
    // silently mis-derive p:spTree's own ordinal as 0 instead of 1
    // whenever a real p:bg is present.
    let sp_tree_ref = csld_cap
        .typed
        .iter()
        .find(|ct| ct.node == sp_tree)
        .map(child_ref)
        .unwrap_or(ChildRef {
            ordinal: 0,
            node: sp_tree,
        });
    let bg_ref = bg_node.and_then(|bn| {
        csld_cap
            .typed
            .iter()
            .find(|ct| ct.node == bn)
            .map(child_ref)
    });
    let (csld_attrs, _) = elem_parts(tree, csld).unwrap_or((&[], &[]));
    let (st_attrs, _) = elem_parts(tree, sp_tree).unwrap_or((&[], &[]));

    Ok(Some(LiftedPart {
        part_name: part_name.to_string(),
        root_node: root,
        root_unknown: root_cap.bag,
        csld: csld_ref,
        csld_unknown_attrs: csld_attrs.to_vec(),
        csld_unknown: csld_cap.bag,
        bg: bg_ref,
        tree: ShapeTree {
            shapes,
            unknown_attrs: st_attrs.to_vec(),
            unknown: st_cap.bag,
            at: sp_tree_ref,
        },
    }))
}

/// `ppt/presentation.xml` -> [`LiftedPresentation`] (see that type's own
/// doc comment for scope: `p:sldSz`/`p:sldIdLst` mined read-only,
/// everything else — including those two elements themselves — preserved
/// wholesale in one root-level bag). Returns `None` when the root isn't a
/// `p:presentation` element at all (i.e. this part isn't
/// presentation.xml-shaped): the same "not this kind of part" signal
/// [`lift_part`] gives for parts without `p:cSld`/`p:spTree`, not an
/// error.
///
/// No `Ctx`/id-allocation machinery here (unlike [`lift_part`]): this
/// slice derives no `ObjectId` for the presentation part or its slide
/// entries at all (SPEC-01's DM-A1 derivation algorithm only ever defines
/// keys for `cNvPr`-bearing shapes and their text descendants — a slide
/// itself has neither, and the full typed `Presentation`/`Slide` graph
/// that would need a `Slide` identity convention is the larger, deferred
/// ticket this type's own doc comment names), so only a namespace index
/// and the diagnostics sink are needed.
pub fn lift_presentation(
    tree: &RawTree,
    part_name: &str,
    diags: &mut Vec<Diagnostic>,
) -> Option<LiftedPresentation> {
    let ns = NsIndex::build(tree);
    let root = tree.root_index();
    if !ns.is_elem(tree, root, Family::Pml, b"presentation") {
        return None;
    }

    let slide_size = mine_sld_sz(tree, &ns, root, part_name, diags);
    let slide_ids = mine_sld_id_lst(tree, &ns, root, part_name, diags);
    let master_ids = mine_sld_master_id_lst(tree, &ns, root, part_name, diags);
    let notes_master_id = mine_notes_master_id(tree, &ns, root, part_name, diags);

    // Nothing is claimed at this level (see `LiftedPresentation`'s own doc
    // comment): every child, including `p:sldSz`/`p:sldIdLst`/
    // `p:sldMasterIdLst`/`p:notesMasterIdLst` themselves, lands in one
    // root-level bag, byte-verbatim.
    let cap = capture_children(tree, root, &mut |_, _| false);
    let (attrs, _) = elem_parts(tree, root).unwrap_or((&[], &[]));

    Some(LiftedPresentation {
        part_name: part_name.to_string(),
        root_node: root,
        slide_size,
        slide_ids,
        master_ids,
        notes_master_id,
        unknown: cap.bag,
        unknown_attrs: attrs.to_vec(),
    })
}

/// Mine `p:sldSz@cx`/`@cy` (`Presentation.slide_size`). `None` covers "no
/// `p:sldSz`" and "present but `cx`/`cy` missing or unparseable" alike —
/// the latter earns an `invalid-value` diagnostic (a required ECMA
/// attribute failing to parse is a genuine anomaly, not a normal absence).
fn mine_sld_sz(
    tree: &RawTree,
    ns: &NsIndex,
    root: usize,
    part_name: &str,
    diags: &mut Vec<Diagnostic>,
) -> Option<SizeEmu> {
    let node = find_child(tree, ns, root, Family::Pml, b"sldSz")?;
    let (attrs, _) = elem_parts(tree, node)?;
    // Returning `None` sends every consumer to its own default slide
    // size, which is exactly `attribute_ignored_default_used`; `raw`
    // carries the authored text when one exists (present-but-unparseable),
    // `""` when the attribute is absent.
    let cx = match parse_num::<i64>(attrs, b"cx") {
        Some(Some(v)) => v,
        _ => {
            diags.push(Diagnostic::InvalidValue {
                part: part_name.to_string(),
                attr: "p:sldSz/@cx".to_string(),
                raw: attr_raw_text(attrs, b"cx"),
                handling: InvalidValueHandling::AttributeIgnoredDefaultUsed,
                clamped_to: None,
                detail: format!("{part_name}: p:sldSz missing/unparseable @cx"),
            });
            return None;
        }
    };
    let cy = match parse_num::<i64>(attrs, b"cy") {
        Some(Some(v)) => v,
        _ => {
            diags.push(Diagnostic::InvalidValue {
                part: part_name.to_string(),
                attr: "p:sldSz/@cy".to_string(),
                raw: attr_raw_text(attrs, b"cy"),
                handling: InvalidValueHandling::AttributeIgnoredDefaultUsed,
                clamped_to: None,
                detail: format!("{part_name}: p:sldSz missing/unparseable @cy"),
            });
            return None;
        }
    };
    Some(SizeEmu { cx, cy })
}

/// Mine `p:sldIdLst/p:sldId` in document order (`Presentation.slide_ids`).
/// Absent `p:sldIdLst` mines an empty list (a valid, if degenerate,
/// zero-slide deck — SPEC-01's own edge-case table), not `None`: unlike
/// `p:sldSz`, an empty/missing slide list is not itself an anomaly.
fn mine_sld_id_lst(
    tree: &RawTree,
    ns: &NsIndex,
    root: usize,
    part_name: &str,
    diags: &mut Vec<Diagnostic>,
) -> Vec<SlideIdRef> {
    let Some(lst) = find_child(tree, ns, root, Family::Pml, b"sldIdLst") else {
        return Vec::new();
    };
    let Some((_, children)) = elem_parts(tree, lst) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut ordinal: u32 = 0;
    for &child in children {
        if !ns.is_elem(tree, child, Family::Pml, b"sldId") {
            continue;
        }
        let Some((attrs, _)) = elem_parts(tree, child) else {
            continue;
        };
        let id = match parse_num::<u32>(attrs, b"id") {
            Some(Some(v)) => Some(v),
            _ => None,
        };
        // `p:sldId` carries *two* `id`-named attributes: the bare `id`
        // (just mined above, the numeric slide id) and the namespaced
        // `r:id` (the relationship reference) — matched by resolved
        // namespace family here (`mine_blip_rels`'s own style), not by a
        // literal `"r:id"` name match, so an XML author aliasing the
        // relationships namespace to a different prefix still resolves
        // correctly (the one place this module's own `attr_decoded`/
        // `parse_num` literal-name convention would silently pick the
        // wrong attribute or miss it entirely).
        let r_id = attrs
            .iter()
            .find(|a| matches!(ns.attr_family(child, &a.name), Some((Family::Rel, b"id"))))
            .and_then(|a| attr_value(&a.value_raw).ok());
        if r_id.is_none() {
            // The entry is still pushed with `r_id: None` (the modeled
            // default -- non-navigable, never dropped), so this is
            // `attribute_ignored_default_used`, not `element_skipped`;
            // `raw: ""` because absent and unresolvable are conflated by
            // the namespace-family find above.
            diags.push(Diagnostic::InvalidValue {
                part: part_name.to_string(),
                attr: "p:sldId/@r:id".to_string(),
                raw: String::new(),
                handling: InvalidValueHandling::AttributeIgnoredDefaultUsed,
                clamped_to: None,
                detail: format!(
                    "{part_name}: p:sldId (ordinal {ordinal}) missing/unresolvable r:id"
                ),
            });
        }
        out.push(SlideIdRef {
            id,
            r_id,
            at: ChildRef {
                ordinal,
                node: child,
            },
        });
        ordinal = ordinal.saturating_add(1);
    }
    out
}

/// Mine `p:sldMasterIdLst/p:sldMasterId` in document order
/// (`LiftedPresentation::master_ids`, the mined-copy precursor to
/// `Presentation.masters`) — the exact [`mine_sld_id_lst`] recipe applied
/// to the master-id list instead of the slide-id list (same two-`id`-
/// attributes-per-element namespace-family match, same "absent list mines
/// an empty `Vec`, not `None`" edge-case posture, same "missing/
/// unresolvable `r:id` is an `invalid-value` diagnostic" anomaly rule —
/// ECMA requires `r:id` on `p:sldMasterId` exactly as it does on
/// `p:sldId`).
fn mine_sld_master_id_lst(
    tree: &RawTree,
    ns: &NsIndex,
    root: usize,
    part_name: &str,
    diags: &mut Vec<Diagnostic>,
) -> Vec<SlideMasterIdRef> {
    let Some(lst) = find_child(tree, ns, root, Family::Pml, b"sldMasterIdLst") else {
        return Vec::new();
    };
    let Some((_, children)) = elem_parts(tree, lst) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut ordinal: u32 = 0;
    for &child in children {
        if !ns.is_elem(tree, child, Family::Pml, b"sldMasterId") {
            continue;
        }
        let Some((attrs, _)) = elem_parts(tree, child) else {
            continue;
        };
        let id = match parse_num::<u32>(attrs, b"id") {
            Some(Some(v)) => Some(v),
            _ => None,
        };
        let r_id = attrs
            .iter()
            .find(|a| matches!(ns.attr_family(child, &a.name), Some((Family::Rel, b"id"))))
            .and_then(|a| attr_value(&a.value_raw).ok());
        if r_id.is_none() {
            // Same `attribute_ignored_default_used`/`raw: ""` reasoning
            // as `mine_sld_id_lst`'s own r:id site.
            diags.push(Diagnostic::InvalidValue {
                part: part_name.to_string(),
                attr: "p:sldMasterId/@r:id".to_string(),
                raw: String::new(),
                handling: InvalidValueHandling::AttributeIgnoredDefaultUsed,
                clamped_to: None,
                detail: format!(
                    "{part_name}: p:sldMasterId (ordinal {ordinal}) missing/unresolvable r:id"
                ),
            });
        }
        out.push(SlideMasterIdRef {
            id,
            r_id,
            at: ChildRef {
                ordinal,
                node: child,
            },
        });
        ordinal = ordinal.saturating_add(1);
    }
    out
}

/// Mine the presentation part's single optional `p:notesMasterIdLst/
/// p:notesMasterId` (`LiftedPresentation::notes_master_id`, the
/// mined-copy precursor to `Presentation.notes_masters`). `None` covers
/// "no `p:notesMasterIdLst` at all", "present but empty" (ECMA allows
/// zero children), and "the one child's `r:id` is missing/unresolvable"
/// alike — see [`NotesMasterIdRef`]'s own doc comment for why there is no
/// bare numeric `id` to mine here, unlike the slide/master-id lists. A
/// missing/unresolvable `r:id` on a present `p:notesMasterId` still earns
/// an `invalid-value` diagnostic (ECMA requires `r:id`), the same anomaly
/// posture [`mine_sld_id_lst`]/[`mine_sld_master_id_lst`] use.
fn mine_notes_master_id(
    tree: &RawTree,
    ns: &NsIndex,
    root: usize,
    part_name: &str,
    diags: &mut Vec<Diagnostic>,
) -> Option<NotesMasterIdRef> {
    let lst = find_child(tree, ns, root, Family::Pml, b"notesMasterIdLst")?;
    let (_, children) = elem_parts(tree, lst)?;
    let child = *children
        .iter()
        .find(|&&c| ns.is_elem(tree, c, Family::Pml, b"notesMasterId"))?;
    let (attrs, _) = elem_parts(tree, child)?;
    let r_id = attrs
        .iter()
        .find(|a| matches!(ns.attr_family(child, &a.name), Some((Family::Rel, b"id"))))
        .and_then(|a| attr_value(&a.value_raw).ok());
    if r_id.is_none() {
        // Same `attribute_ignored_default_used`/`raw: ""` reasoning as
        // `mine_sld_id_lst`'s own r:id site.
        diags.push(Diagnostic::InvalidValue {
            part: part_name.to_string(),
            attr: "p:notesMasterId/@r:id".to_string(),
            raw: String::new(),
            handling: InvalidValueHandling::AttributeIgnoredDefaultUsed,
            clamped_to: None,
            detail: format!("{part_name}: p:notesMasterId missing/unresolvable r:id"),
        });
    }
    Some(NotesMasterIdRef {
        r_id,
        at: ChildRef {
            ordinal: 0,
            node: child,
        },
    })
}
