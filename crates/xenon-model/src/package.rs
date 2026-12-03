//! Package assembly: the start of the W4 model lift (SPEC-03 read path
//! through IO-A1/IO-A8, consumed from above per the ARCH-REQ-1 provisional
//! edge set — xenon-model is the first crate allowed to see both the
//! container (xenon-opc) and XML (xenon-xml)).
//!
//! `Package::open` runs: container read (IO-A3/A5/A2 via xenon-opc) →
//! parts materialized in member order with bytes as the serialization
//! authority (IO-REQ-6, IO-INV-5) → `[Content_Types].xml` parsed through
//! the hardened front door into the IO-A8 map (missing/unparseable is the
//! fatal missing-content-types class) → every rels part parsed and the
//! IO-A1 graph built → the step-4 officeDocument gate (zero => fatal
//! `E_MALFORMED_REQUIRED`; multiple => first + `invalid-structure`;
//! absent target => the fatal missing-presentation.xml class). All other
//! anomalies are diagnostics, never errors (API-REQ-16 posture).

use std::cell::OnceCell;
use std::collections::BTreeMap;
use std::sync::Arc;

use crate::content_types::ContentTypeMap;
use crate::diag::{Diagnostic, InvalidValueHandling};
use crate::lift::{NS_DML, NS_PML, NS_REL};
use crate::rels::{self, RelGraph};
use xenon_opc::container::{
    member_raw_slice, read_inventory, read_member_bytes, ContainerError, ContainerNote,
    MemberEntry, OpcLimits, PartInventory, QuarantineReason, METHOD_DEFLATE, METHOD_STORED,
};
use xenon_opc::fingerprint::input_sha256_hex;
use xenon_xml::guard::XmlLimits;
use xenon_xml::rawtree::{RawKind, RawTree, XmlError};

/// Fatal package-open failures. Container errors pass through typed;
/// `MalformedRequired` is SPEC-03's fatal class (missing content types /
/// no officeDocument rel / missing presentation.xml), mapping to the
/// frozen catalog's `E_MALFORMED_REQUIRED` at the xenon-core boundary
/// (same posture as `ContainerError`'s documented mapping).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PackageError {
    /// The container layer refused the bytes (IO-A3/A5/A2 fatal classes).
    Container(ContainerError),
    /// A required structural element is missing or unusable.
    MalformedRequired {
        /// Which required element (diagnostic text).
        detail: &'static str,
    },
}

impl core::fmt::Display for PackageError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            PackageError::Container(e) => write!(f, "{e}"),
            PackageError::MalformedRequired { detail } => {
                write!(f, "E_MALFORMED_REQUIRED: {detail}")
            }
        }
    }
}

impl std::error::Error for PackageError {}

impl From<ContainerError> for PackageError {
    fn from(e: ContainerError) -> Self {
        PackageError::Container(e)
    }
}

/// SPEC-03 data-structure table's `Part.variant` (IO-REQ-14/19): which
/// OOXML markup-namespace family a part's own content declares. `Default`
/// is `Transitional` (the table's default column). `Na` covers OPC
/// infrastructure parts whose schemas never differ across the split
/// ([Content_Types].xml, `*.rels`, core/app properties) as well as any
/// part with no parseable XML or no recognized content namespace at all —
/// the fact genuinely doesn't apply there, so it is recorded rather than
/// guessed at `Transitional`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OoxmlVariant {
    #[default]
    Transitional,
    Strict,
    Na,
}

/// One package part (SPEC-03 data-structure table): normalized name,
/// original decompressed bytes (the serialization authority, IO-REQ-6),
/// and the lazily parsed raw tree (IO-REQ-13).
#[derive(Debug)]
pub struct Part {
    name: String,
    /// Shared, not copied, between a package and the one reopened from it
    /// after an edit ([`Package::reopen`]): an edit rewrites one part, and
    /// every other part of the next package is these same bytes.
    bytes: Arc<Vec<u8>>,
    xml: OnceCell<RawTree>,
}

impl Part {
    /// The part name in lookup form (leading `/`, case preserved,
    /// %-sequences never decoded — SPEC-03 §"Part-name normalization").
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Original decompressed content — the serialization authority
    /// (IO-REQ-6); never dropped (IO-REQ-16 baseline: bytes x1.0).
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// The part's raw tree, parsed on first access (IO-REQ-13:
    /// `OnceCell<RawTree>`), through the SEC-REQ-2 front door — guard
    /// violations and parse failures surface typed and cache nothing, so
    /// the malformed-part class stays recoverable at every call site.
    pub fn xml(&self, limits: &XmlLimits) -> Result<&RawTree, XmlError> {
        if let Some(tree) = self.xml.get() {
            return Ok(tree);
        }
        let tree = RawTree::parse(&self.bytes, limits)?;
        Ok(self.xml.get_or_init(|| tree))
    }

    /// Whether the raw tree is currently materialized (the IO-REQ-13
    /// laziness observable; also the IO-A5 step-4 drop-candidate test).
    pub fn xml_parsed(&self) -> bool {
        self.xml.get().is_some()
    }

    /// Drop the raw tree (IO-REQ-16: raw trees are droppable-after-lift
    /// under the memory policy; re-materializable on demand, IO-A5 step
    /// 3). The bytes are untouched.
    pub fn drop_xml(&mut self) {
        self.xml.take();
    }

    /// `Part.variant` (IO-REQ-14/19), computed lazily: the spec's data
    /// table lists this as a plain per-part field, but computing it
    /// requires the part's parsed tree, and `Package::open` must not
    /// eagerly parse every part just to record this fact (IO-REQ-13 —
    /// the same posture `xml()` already holds, pinned by
    /// `part_xml_is_lazy_and_parses_once`). First call parses the part
    /// through the normal `xml()` front door if not already parsed (and
    /// reuses whatever tree is already cached); an unparseable part
    /// reports `Na` without caching anything, mirroring `xml()`'s
    /// failed-parses-cache-nothing rule.
    pub fn variant(&self, limits: &XmlLimits) -> OoxmlVariant {
        match self.xml(limits) {
            Ok(tree) => detect_variant(tree),
            Err(_) => OoxmlVariant::Na,
        }
    }
}

/// `Part::variant`'s detection rule: scan every `xmlns`/`xmlns:*`
/// declaration on every element of the tree (flat iteration over
/// `RawTree`'s node arena — no recursion, IO-REQ-15 posture) for one of
/// the three OOXML content namespaces the P0 subset recognizes
/// (`lift::NS_PML/NS_DML/NS_REL` — kept as the single source so this
/// stays in lockstep with the read posture, IO-REQ-19). `Strict` wins if
/// both halves somehow appear in one part (a genuine mix is already
/// pathological; reporting "at least one Strict declaration exists" is
/// more useful than silently preferring `Transitional`). Neither half
/// appearing anywhere is `Na` (see `OoxmlVariant::Na`'s doc).
fn detect_variant(tree: &RawTree) -> OoxmlVariant {
    let families: [&[&[u8]]; 3] = [NS_PML, NS_DML, NS_REL];
    let mut saw_transitional = false;
    let mut saw_strict = false;
    for i in 0..tree.len() {
        let RawKind::Element { attrs, .. } = &tree.node(i).kind else {
            continue;
        };
        for attr in attrs {
            if attr.name != b"xmlns" && !attr.name.starts_with(b"xmlns:") {
                continue;
            }
            let v = attr.value_raw.as_slice();
            for fam in families {
                if fam[0] == v {
                    saw_transitional = true;
                } else if fam[1] == v {
                    saw_strict = true;
                }
            }
        }
    }
    match (saw_transitional, saw_strict) {
        (_, true) => OoxmlVariant::Strict,
        (true, false) => OoxmlVariant::Transitional,
        (false, false) => OoxmlVariant::Na,
    }
}

/// A member whose name never becomes a part name (SPEC-03 edge table:
/// quarantined entries are inaccessible by name but their bytes are
/// preserved for round-trip; SEC-REQ-3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuarantinedMember {
    /// The member name bytes exactly as stored.
    pub name_raw: Vec<u8>,
    /// Why the name is quarantined.
    pub reason: QuarantineReason,
    /// The member's bytes when extractable (`None` when the member itself
    /// was malformed — recorded via a `malformed-part` diagnostic).
    pub bytes: Option<Vec<u8>>,
}

/// The opened package: parts in input member order (IO-INV-5), the IO-A8
/// content-type map, the IO-A1 relationship graph, and every recoverable
/// anomaly as a diagnostic.
#[derive(Debug)]
pub struct Package {
    parts: Vec<Part>,
    /// name -> index into `parts`; later members overwrite (the SPEC-03
    /// duplicate-member rule: last wins content, both recorded).
    lookup: BTreeMap<String, usize>,
    quarantined: Vec<QuarantinedMember>,
    content_types: ContentTypeMap,
    rels: RelGraph,
    diagnostics: Vec<Diagnostic>,
    /// LH/CD discrepancy notes per member (SPEC-03 `risk_notes` feed),
    /// keyed by part name, member order.
    container_notes: Vec<(String, ContainerNote)>,
    /// IO-REQ-23: SHA-256 of the *entire* input byte stream exactly as
    /// given to `open`, hashed before any ZIP/OPC interpretation — the
    /// value a report envelope's `input_sha256` field (Appendix E) would
    /// carry verbatim. Computed once, over the same `bytes` slice every
    /// other step below interprets, never over anything decoded/rebuilt
    /// from it. [`Package::reopen`] leaves it to be computed when it is
    /// first wanted ([`Package::fingerprint`]).
    input_sha256: OnceCell<String>,
}

/// What reading a package's members gives: the parts, and what was noted
/// while reading them. The first half of [`Package::open`]; the second
/// ([`Package::assemble`]) builds the content types and the relationship
/// graph over it.
#[derive(Default)]
struct Members {
    parts: Vec<Part>,
    lookup: BTreeMap<String, usize>,
    quarantined: Vec<QuarantinedMember>,
    diagnostics: Vec<Diagnostic>,
    container_notes: Vec<(String, ContainerNote)>,
}

/// One member of the package a reopened one is an edit of: where its
/// still-compressed bytes are, how the directory describes them, and the
/// part they were inflated to.
struct KeptMember<'a> {
    entry: &'a MemberEntry,
    raw: &'a [u8],
    bytes: &'a Arc<Vec<u8>>,
}

/// How often each part name occurs in an inventory. A name that occurs
/// more than once is the duplicate-member case (last wins, both
/// recorded), which is read in full rather than reasoned about.
fn name_counts(inventory: &PartInventory) -> BTreeMap<String, usize> {
    let mut counts = BTreeMap::new();
    for name in inventory.members.iter().filter_map(MemberEntry::part_name) {
        *counts.entry(name).or_insert(0) += 1;
    }
    counts
}

/// The members of `previous_bytes` that a package reopened from an edit
/// of them may take over unread: each uniquely named member whose raw
/// bytes can be located and whose part `previous` holds.
fn kept_members<'a>(
    previous: &'a Package,
    previous_bytes: &'a [u8],
    inventory: &'a PartInventory,
    opc_limits: &OpcLimits,
) -> BTreeMap<String, KeptMember<'a>> {
    let counts = name_counts(inventory);
    let mut kept = BTreeMap::new();
    for entry in &inventory.members {
        let Some(name) = entry.part_name() else {
            continue;
        };
        if counts.get(&name) != Some(&1) {
            continue;
        }
        let (Ok((raw, _)), Some(part)) = (
            member_raw_slice(previous_bytes, entry, opc_limits),
            previous.part(&name),
        ) else {
            continue;
        };
        kept.insert(
            name,
            KeptMember {
                entry,
                raw,
                bytes: &part.bytes,
            },
        );
    }
    kept
}

/// The part for member `entry` of `bytes`, taken over from the package
/// this one is an edit of -- when it is certain that reading the member
/// would give exactly that part: the directory describes the two members
/// alike, their still-compressed bytes are the same bytes, and the part's
/// size is within every ceiling [`read_member_bytes`] holds a member to
/// under `opc_limits` (which need not be the limits the earlier package
/// was opened under). The notes are the new member's own: they are about
/// its header, which the edit rewrote.
fn taken_over(
    kept: &BTreeMap<String, KeptMember<'_>>,
    bytes: &[u8],
    entry: &MemberEntry,
    name: &str,
    opc_limits: &OpcLimits,
) -> Option<(Arc<Vec<u8>>, Vec<ContainerNote>)> {
    let was = kept.get(name)?;
    let alike = was.entry.method == entry.method
        && was.entry.crc32 == entry.crc32
        && was.entry.compressed_size == entry.compressed_size
        && was.entry.uncompressed_size == entry.uncompressed_size;
    if !alike {
        return None;
    }
    let len = was.bytes.len() as u64;
    let within = match entry.method {
        METHOD_STORED => {
            entry.compressed_size <= opc_limits.max_part_bytes
                && entry.compressed_size <= entry.uncompressed_size
        }
        METHOD_DEFLATE => {
            len <= opc_limits.max_part_bytes
                && len <= entry.uncompressed_size
                && len
                    <= entry
                        .compressed_size
                        .saturating_mul(opc_limits.max_part_ratio)
        }
        _ => false,
    };
    if !within {
        return None;
    }
    let (raw, notes) = member_raw_slice(bytes, entry, opc_limits).ok()?;
    (raw == was.raw).then(|| (Arc::clone(was.bytes), notes))
}

impl Package {
    /// Open a package: IO-A3/A5/A2 container read, part materialization,
    /// IO-A8 content types, IO-A1 relationship graph, officeDocument gate.
    pub fn open(
        bytes: &[u8],
        opc_limits: &OpcLimits,
        xml_limits: &XmlLimits,
    ) -> Result<Package, PackageError> {
        // IO-REQ-23: fingerprint the raw input first, over the exact same
        // `bytes` slice every step below reads from — before any
        // ZIP/OPC interpretation, so a malformed/fatal-class container
        // still gets hashed correctly if a future caller wants the
        // fingerprint alongside a failed-open report (not wired to one
        // yet: `open` currently returns it only on success, via the
        // `Package` it builds).
        let input_sha256 = OnceCell::from(input_sha256_hex(bytes));

        let inventory = read_inventory(bytes, opc_limits)?;
        let members = Self::read_members(bytes, &inventory, opc_limits, &BTreeMap::new());
        Self::assemble(members, input_sha256, xml_limits)
    }

    /// Open `bytes`, an edit of `previous_bytes`, which `previous` was
    /// opened from -- **the package [`Package::open`] would return for
    /// `bytes`, without reading again what the edit did not change.**
    ///
    /// An edit rewrites one or two small parts of a package and copies
    /// every other member across untouched; opening the result from
    /// nothing inflates all of them again, pictures included, and hashes
    /// the whole file -- work proportional to the size of the document for
    /// a change of a few bytes, repeated for every op of a transaction.
    /// Here a member that is byte for byte a member of the same name in
    /// `previous_bytes` is not read again: its part is the one `previous`
    /// holds, shared. Everything built over the parts -- content types,
    /// the relationship graph, every diagnostic -- is built afresh, as
    /// `open` builds it.
    ///
    /// The fingerprint of the input is not computed here either: it is
    /// computed when first asked for with the input in hand
    /// ([`Package::fingerprint`]), and until then
    /// [`Package::input_sha256`] is empty.
    ///
    /// `previous` must be the package `previous_bytes` opens to. Nothing
    /// is assumed about how `bytes` came from them: a member that is not
    /// found the same in both is simply read.
    ///
    /// # Errors
    /// What [`Package::open`] returns for `bytes`.
    pub fn reopen(
        previous: &Package,
        previous_bytes: &[u8],
        bytes: &[u8],
        opc_limits: &OpcLimits,
        xml_limits: &XmlLimits,
    ) -> Result<Package, PackageError> {
        let inventory = read_inventory(bytes, opc_limits)?;
        // An earlier input that no longer reads as a package lends nothing.
        let earlier = read_inventory(previous_bytes, opc_limits).ok();
        let kept = earlier.as_ref().map_or_else(BTreeMap::new, |earlier| {
            kept_members(previous, previous_bytes, earlier, opc_limits)
        });
        let members = Self::read_members(bytes, &inventory, opc_limits, &kept);
        Self::assemble(members, OnceCell::new(), xml_limits)
    }

    /// Materialize the parts of `bytes` in member order, taking over from
    /// `kept` each part that reading would only produce again.
    fn read_members(
        bytes: &[u8],
        inventory: &PartInventory,
        opc_limits: &OpcLimits,
        kept: &BTreeMap<String, KeptMember<'_>>,
    ) -> Members {
        let mut read = Members::default();
        let counts = if kept.is_empty() {
            BTreeMap::new()
        } else {
            name_counts(inventory)
        };
        for entry in &inventory.members {
            match entry.part_name() {
                Some(name) => {
                    let unread = (counts.get(&name) == Some(&1))
                        .then(|| taken_over(kept, bytes, entry, &name, opc_limits))
                        .flatten();
                    let member = match unread {
                        Some(taken) => Ok(taken),
                        None => read_member_bytes(bytes, entry, opc_limits)
                            .map(|m| (Arc::new(m.bytes), m.notes)),
                    };
                    match member {
                        Ok((part_bytes, notes)) => {
                            for note in notes {
                                read.container_notes.push((name.clone(), note));
                            }
                            let idx = read.parts.len();
                            if read.lookup.insert(name.clone(), idx).is_some() {
                                // Edge table: duplicate member name — last wins
                                // content; both recorded; duplicate-part warn.
                                read.diagnostics
                                    .push(Diagnostic::DuplicatePartName { name: name.clone() });
                            }
                            read.parts.push(Part {
                                name,
                                bytes: part_bytes,
                                xml: OnceCell::new(),
                            });
                        }
                        Err(e) => {
                            // Recoverable class: malformed part — diagnose,
                            // continue (IO-REQ-15).
                            read.diagnostics.push(Diagnostic::MalformedPart {
                                name,
                                detail: e.to_string(),
                            });
                        }
                    }
                }
                None => {
                    let reason = match entry.quarantine {
                        Some(reason) => reason,
                        // part_name() is None only for quarantined
                        // entries; keep the arm total anyway.
                        None => QuarantineReason::NotUtf8,
                    };
                    let member_bytes = read_member_bytes(bytes, entry, opc_limits).ok();
                    if member_bytes.is_none() {
                        read.diagnostics.push(Diagnostic::MalformedPart {
                            name: String::from_utf8_lossy(&entry.name_raw).into_owned(),
                            detail: String::from("quarantined member bytes unreadable"),
                        });
                    }
                    read.quarantined.push(QuarantinedMember {
                        name_raw: entry.name_raw.clone(),
                        reason,
                        bytes: member_bytes.map(|m| m.bytes),
                    });
                }
            }
        }
        read
    }

    /// Build the package over its materialized parts: IO-A8 content
    /// types, the IO-A1 relationship graph, the officeDocument gate, and
    /// the role/type check.
    fn assemble(
        members: Members,
        input_sha256: OnceCell<String>,
        xml_limits: &XmlLimits,
    ) -> Result<Package, PackageError> {
        let Members {
            parts,
            lookup,
            quarantined,
            mut diagnostics,
            container_notes,
        } = members;

        // IO-A8: content types (fatal class: missing content types).
        let ct_idx = lookup.get("/[Content_Types].xml").copied();
        let content_types = match ct_idx.and_then(|i| parts.get(i)) {
            None => {
                return Err(PackageError::MalformedRequired {
                    detail: "missing [Content_Types].xml",
                })
            }
            Some(part) => match part.xml(xml_limits) {
                Err(_) => {
                    return Err(PackageError::MalformedRequired {
                        detail: "unparseable [Content_Types].xml",
                    })
                }
                Ok(tree) => {
                    let (map, ct_diags) = ContentTypeMap::from_tree(tree);
                    diagnostics.extend(ct_diags);
                    map
                }
            },
        };

        // IO-A1 step 1: edge list in file order per rels part, rels parts
        // in member order (IO-INV-5 determinism). The winning index for a
        // duplicated rels-part name is the lookup's (last wins).
        let mut rows = Vec::new();
        for (idx, part) in parts.iter().enumerate() {
            let Some(source) = rels_owner(&part.name) else {
                continue;
            };
            if lookup.get(part.name.as_str()) != Some(&idx) {
                continue; // superseded duplicate member
            }
            match part.xml(xml_limits) {
                Ok(tree) => rows.extend(rels::parse_rels_tree(tree, &source, &mut diagnostics)),
                Err(e) => {
                    // Recoverable: malformed rels part — bytes retained,
                    // edges skipped, diagnose, continue.
                    diagnostics.push(Diagnostic::MalformedPart {
                        name: part.name.clone(),
                        detail: e.to_string(),
                    });
                }
            }
        }

        let part_names: Vec<String> = parts.iter().map(|p| p.name.clone()).collect();
        let (mut rels, od_edges) = rels::build_graph(rows, &part_names, &mut diagnostics);

        // IO-A1 step 4: exactly one package-level officeDocument edge.
        let Some(&first_od) = od_edges.first() else {
            return Err(PackageError::MalformedRequired {
                detail: "no package-level officeDocument relationship",
            });
        };
        if od_edges.len() > 1 {
            diagnostics.push(Diagnostic::InvalidStructure {
                detail: format!(
                    "{} package-level officeDocument relationships; first in file order wins",
                    od_edges.len()
                ),
            });
        }
        if rels
            .edges()
            .get(first_od)
            .and_then(|e| e.navigable_target())
            .is_none()
        {
            // SPEC-03 fatal class: missing presentation.xml.
            return Err(PackageError::MalformedRequired {
                detail: "officeDocument target part is missing",
            });
        }
        rels.office_document = Some(first_od);

        role_type_mismatches(&parts, &lookup, &rels, &content_types, &mut diagnostics);

        Ok(Package {
            parts,
            lookup,
            quarantined,
            content_types,
            rels,
            diagnostics,
            container_notes,
            input_sha256,
        })
    }

    /// Parts in input member order (IO-INV-5), duplicates included (the
    /// duplicate-member rule records both).
    pub fn parts(&self) -> &[Part] {
        &self.parts
    }

    /// Part by lookup-form name, byte-exact (SPEC-03 §"Part-name
    /// normalization": case preserved and significant for parts; the
    /// single case-insensitive comparison is IO-A8 extension matching).
    /// Duplicated names resolve to the last member (edge table).
    pub fn part(&self, name: &str) -> Option<&Part> {
        self.lookup.get(name).and_then(|&i| self.parts.get(i))
    }

    /// Mutable part access (drop-after-lift plumbing, IO-REQ-16).
    pub fn part_mut(&mut self, name: &str) -> Option<&mut Part> {
        let idx = self.lookup.get(name).copied()?;
        self.parts.get_mut(idx)
    }

    /// Quarantined members (bytes preserved, never part-named — SEC-REQ-3).
    pub fn quarantined(&self) -> &[QuarantinedMember] {
        &self.quarantined
    }

    /// The IO-A8 content-type map.
    pub fn content_types(&self) -> &ContentTypeMap {
        &self.content_types
    }

    /// The IO-A1 relationship graph.
    pub fn rel_graph(&self) -> &RelGraph {
        &self.rels
    }

    /// Every recoverable anomaly the open observed, in processing order
    /// (report content, never errors — API-REQ-16).
    pub fn diagnostics(&self) -> &[Diagnostic] {
        &self.diagnostics
    }

    /// LH/CD discrepancy notes per part (the `risk_notes` feed).
    pub fn container_notes(&self) -> &[(String, ContainerNote)] {
        &self.container_notes
    }

    /// IO-REQ-23: SHA-256 of the entire input byte stream, as 64
    /// lowercase hex characters — the `input_sha256` report-envelope
    /// field (Appendix E), hashed before any ZIP/OPC interpretation.
    pub fn input_sha256(&self) -> &str {
        self.input_sha256.get().map_or("", String::as_str)
    }

    /// The fingerprint [`Package::input_sha256`] names, computed now if it
    /// has not been yet. `input` must be the bytes this package was opened
    /// (or reopened) from: a package made by [`Package::reopen`] has no
    /// fingerprint until this is called with them.
    pub fn fingerprint(&self, input: &[u8]) -> &str {
        self.input_sha256.get_or_init(|| input_sha256_hex(input))
    }
}

/// A14 role/type mismatch, for every part of an assembled package: see the
/// rule in the body.
fn role_type_mismatches(
    parts: &[Part],
    lookup: &BTreeMap<String, usize>,
    rels: &RelGraph,
    content_types: &ContentTypeMap,
    diagnostics: &mut Vec<Diagnostic>,
) {
    // A14 role/type mismatch (SPEC-03 §"Part-name normalization &
    // classification reference", the normative classification-
    // precedence rule): a part's role comes from the relationship(s)
    // targeting it, its declared type from content types, both
    // recorded, and a disagreement is an `invalid-value` diagnostic
    // naming both. Scoped to the P0 role table (`ROLE_CONTENT_TYPES`)
    // and only when a type is genuinely declared (Override or
    // Default) — `Unknown` (no content-type mapping at all) is the
    // separate "unknown content type" class, not this rule.
    for (idx, part) in parts.iter().enumerate() {
        if lookup.get(part.name.as_str()) != Some(&idx) {
            continue; // superseded duplicate member; winner is checked
        }
        let Some(role) = role_of(&part.name, rels) else {
            continue;
        };
        let Some(expected) = expected_content_type(role) else {
            continue; // role outside the P0-scoped table: not checked
        };
        let resolution = content_types.content_type_of(&part.name);
        if let Some(declared) = resolution.content_type() {
            if declared != expected {
                // `attr` names the winning content-types row kind the
                // declared type actually came from (`CtResolution`
                // knows which); `handling` is the one truthful fit in
                // Appendix E's closed three-value set: nothing is
                // skipped and nothing clamped -- the declared value is
                // recorded but not *used* for classification (the
                // rel-derived role's expected content type governs,
                // per this rule's own classification-precedence
                // comment above), which is exactly
                // "attribute ignored, default used" with the
                // role-derived expectation standing as the default.
                let attr = match resolution {
                    crate::content_types::CtResolution::Override(_) => "Override/@ContentType",
                    crate::content_types::CtResolution::Default(_) => "Default/@ContentType",
                    // Unreachable: `content_type()` returned `Some`.
                    crate::content_types::CtResolution::Unknown => "Override/@ContentType",
                };
                diagnostics.push(Diagnostic::InvalidValue {
                    part: part.name.clone(),
                    attr: attr.to_string(),
                    raw: declared.to_string(),
                    handling: InvalidValueHandling::AttributeIgnoredDefaultUsed,
                    clamped_to: None,
                    detail: format!(
                        "{}: role (from rel type) is \"{role}\", which expects content \
                         type \"{expected}\", but the declared content type is \"{declared}\"",
                        part.name
                    ),
                });
            }
        }
    }
}

/// Map a rels-part name to its owner: `/_rels/.rels` -> the package
/// source, `/a/b/_rels/c.ext.rels` -> `/a/b/c.ext`. `None` for ordinary
/// parts (including malformed `_rels` shapes, which stay plain parts).
fn rels_owner(name: &str) -> Option<String> {
    let (dir, file) = name.rsplit_once('/')?;
    let base = file.strip_suffix(".rels")?;
    let parent = dir.strip_suffix("_rels")?;
    if !parent.ends_with('/') {
        return None;
    }
    if base.is_empty() {
        // Only the package rels part has an empty base name.
        return (parent == "/" && file == ".rels").then(|| String::from(rels::PACKAGE_SOURCE));
    }
    Some(format!("{parent}{base}"))
}

// ------------------------------------------------------- A14 role/type

/// P0-scoped role -> canonical content-type table (ECMA-376/ISO-29500
/// leaf content types; verified against the 00_smoke corpus's own
/// `[Content_Types].xml` rows before landing this check). A role absent
/// here is simply not checked yet, never asserted correct — deliberately
/// narrow: `officeDocument`/`presentation` is excluded even though the
/// officeDocument gate above already resolves that role, because several
/// existing rel-graph fixtures (this crate's own test suites) legitimately
/// use a generic `application/xml` content type for `presentation.xml`
/// while testing unrelated graph properties; adding that role here would
/// make this check fire on fixtures it was never meant to judge. Expand
/// this table only alongside fixtures that pin the new row's expected
/// value (same discipline as `lift::NS_PML/NS_DML/NS_REL`).
const ROLE_CONTENT_TYPES: &[(&str, &str)] = &[
    (
        "slide",
        "application/vnd.openxmlformats-officedocument.presentationml.slide+xml",
    ),
    (
        "slideLayout",
        "application/vnd.openxmlformats-officedocument.presentationml.slideLayout+xml",
    ),
    (
        "slideMaster",
        "application/vnd.openxmlformats-officedocument.presentationml.slideMaster+xml",
    ),
    (
        "theme",
        "application/vnd.openxmlformats-officedocument.theme+xml",
    ),
];

/// The A14 role name a relationship's `Type` URI implies: its last path
/// segment. Stable across the Transitional/Strict URI bases by
/// ISO/IEC-29500's own construction — both families append the identical
/// leaf name after their differing host+path prefix (already relied on by
/// `rels::OFFICE_DOCUMENT_TYPE`/`_STRICT`, which differ only there).
fn role_from_type_uri(type_uri: &str) -> &str {
    type_uri.rsplit('/').next().unwrap_or(type_uri)
}

/// A part's role per A14: the type of the first edge (rels-graph order)
/// that actually navigates to it (`navigable_target` already excludes
/// dangling/self-loop/external — none of those establish a real role).
/// Multiple differently-typed incoming edges are not a case the spec text
/// discusses; first-wins is this reader's documented tie-break, consistent
/// with IO-A1's other first-wins rules.
fn role_of<'a>(part_name: &str, rels: &'a RelGraph) -> Option<&'a str> {
    rels.edges()
        .iter()
        .find(|e| e.navigable_target() == Some(part_name))
        .map(|e| role_from_type_uri(&e.type_uri))
}

/// The canonical content type `ROLE_CONTENT_TYPES` pins for `role`, if any.
fn expected_content_type(role: &str) -> Option<&'static str> {
    ROLE_CONTENT_TYPES
        .iter()
        .find(|(r, _)| *r == role)
        .map(|(_, ct)| *ct)
}
