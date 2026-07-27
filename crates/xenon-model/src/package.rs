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

use crate::content_types::ContentTypeMap;
use crate::diag::Diagnostic;
use crate::rels::{self, RelGraph};
use xenon_opc::container::{
    read_inventory, read_member_bytes, ContainerError, ContainerNote, OpcLimits, QuarantineReason,
};
use xenon_xml::guard::XmlLimits;
use xenon_xml::rawtree::{RawTree, XmlError};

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

/// One package part (SPEC-03 data-structure table): normalized name,
/// original decompressed bytes (the serialization authority, IO-REQ-6),
/// and the lazily parsed raw tree (IO-REQ-13).
///
/// The `OoxmlVariant` field of the spec table (IO-REQ-14/19) is not yet
/// carried — variant detection lands with the per-part lift; recording a
/// constant would be a false claim.
#[derive(Debug)]
pub struct Part {
    name: String,
    bytes: Vec<u8>,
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
}

impl Package {
    /// Open a package: IO-A3/A5/A2 container read, part materialization,
    /// IO-A8 content types, IO-A1 relationship graph, officeDocument gate.
    pub fn open(
        bytes: &[u8],
        opc_limits: &OpcLimits,
        xml_limits: &XmlLimits,
    ) -> Result<Package, PackageError> {
        let inventory = read_inventory(bytes, opc_limits)?;

        let mut parts: Vec<Part> = Vec::new();
        let mut lookup: BTreeMap<String, usize> = BTreeMap::new();
        let mut quarantined: Vec<QuarantinedMember> = Vec::new();
        let mut diagnostics: Vec<Diagnostic> = Vec::new();
        let mut container_notes: Vec<(String, ContainerNote)> = Vec::new();

        for entry in &inventory.members {
            match entry.part_name() {
                Some(name) => match read_member_bytes(bytes, entry, opc_limits) {
                    Ok(member) => {
                        for note in member.notes {
                            container_notes.push((name.clone(), note));
                        }
                        let idx = parts.len();
                        if lookup.insert(name.clone(), idx).is_some() {
                            // Edge table: duplicate member name — last wins
                            // content; both recorded; duplicate-part warn.
                            diagnostics.push(Diagnostic::DuplicatePartName { name: name.clone() });
                        }
                        parts.push(Part {
                            name,
                            bytes: member.bytes,
                            xml: OnceCell::new(),
                        });
                    }
                    Err(e) => {
                        // Recoverable class: malformed part — diagnose,
                        // continue (IO-REQ-15).
                        diagnostics.push(Diagnostic::MalformedPart {
                            name,
                            detail: e.to_string(),
                        });
                    }
                },
                None => {
                    let reason = match entry.quarantine {
                        Some(reason) => reason,
                        // part_name() is None only for quarantined
                        // entries; keep the arm total anyway.
                        None => QuarantineReason::NotUtf8,
                    };
                    let member_bytes = read_member_bytes(bytes, entry, opc_limits).ok();
                    if member_bytes.is_none() {
                        diagnostics.push(Diagnostic::MalformedPart {
                            name: String::from_utf8_lossy(&entry.name_raw).into_owned(),
                            detail: String::from("quarantined member bytes unreadable"),
                        });
                    }
                    quarantined.push(QuarantinedMember {
                        name_raw: entry.name_raw.clone(),
                        reason,
                        bytes: member_bytes.map(|m| m.bytes),
                    });
                }
            }
        }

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

        Ok(Package {
            parts,
            lookup,
            quarantined,
            content_types,
            rels,
            diagnostics,
            container_notes,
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
