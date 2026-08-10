//! xenon-sbom-gen: SPEC-18 "SBOM & signing detail" (REL-REQ-3) -- generates
//! an SPDX-2.3-shaped JSON SBOM from the two files the spec names as the
//! source of truth: "SPDX JSON generated from the lockfiles + assets.lock
//! (fonts and vendored data are components too -- an SBOM that lists crates
//! but not the bundled fonts would misstate the supply chain)".
//!
//! Concretely, "the lockfiles" here means `specs/dependencies-v0.1.toml`
//! (ARCH-REQ-18's pinned manifest, which already carries a `license` field
//! per dependency alongside its `Cargo.lock`-mirrored version/checksum --
//! the raw `Cargo.lock` alone carries no licence field to build a real SBOM
//! from) plus the workspace member crates themselves. `specs/assets.lock`
//! supplies the vendored-asset half (fonts, geometry/Unicode data).
//!
//! Implementation notes (same posture as `crates/xenon-core/tests/
//! license_gate.rs`, whose own doc comment states the precedent this crate
//! follows): hand-rolled line scanning instead of a TOML-parsing crate,
//! because both source files are simple enough (line-oriented, one
//! `key = "value"` per line, no nested inline tables, no escaped quotes in
//! any of the *specific* fields this crate reads) that a small hand parser
//! is exact, not an approximation -- and pulling in `toml`/`serde` for a
//! release-tooling crate would itself need a fresh dependency-intake note
//! (REL-REQ-5), which a hand parser avoids entirely. JSON is emitted the
//! same hand-rolled way for the same reason (no `serde_json` in the
//! workspace's approved set yet).
#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::fmt;

// ---------------------------------------------------------------------
// Parsed source records
// ---------------------------------------------------------------------

/// Whether a `specs/dependencies-v0.1.toml` row is a direct or a transitive
/// dependency (`kind = "direct" | "transitive"`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum DependencyKind {
    Direct,
    Transitive,
}

/// One `[[dependency]]` row of `specs/dependencies-v0.1.toml`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DependencyRecord {
    pub name: String,
    pub version: String,
    pub license: String,
    pub checksum: Option<String>,
    pub kind: DependencyKind,
}

/// One `[[asset]]` row of `specs/assets.lock`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssetRecord {
    pub id: String,
    pub version: String,
    pub sha256: String,
    pub license_spdx: String,
    pub status: String,
}

/// One workspace member crate (from the root `Cargo.toml`'s `[workspace]
/// members` list plus that member's own `Cargo.toml` `name` field).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceCrateRecord {
    pub name: String,
    pub version: String,
}

/// Every way generation or validation can fail. Fails closed throughout:
/// a record missing a required field, a duplicate (name, version) pair, or
/// a vendored asset still carrying `assets.lock`'s own "pending" sentinel
/// is an error, never a silently-dropped or silently-fabricated entry
/// (`specs/assets.lock`'s own honesty rule: "NEVER replace 'pending' with
/// an invented value: fabricated pins are worse than absent pins" --
/// applied here to mean a vendored-status asset with a still-pending hash
/// blocks SBOM generation rather than shipping a lying artifact list).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SbomError {
    DependencyBlockMissingField {
        block_index: usize,
        field: &'static str,
    },
    DependencyBlockBadKind {
        block_index: usize,
        value: String,
    },
    AssetBlockMissingField {
        block_index: usize,
        field: &'static str,
    },
    DuplicateDependency {
        name: String,
        version: String,
    },
    VendoredAssetMissingHash {
        id: String,
    },
    VendoredAssetMissingLicense {
        id: String,
    },
    WorkspaceMembersNotFound,
    /// [`parse_spdx_json`]'s top-level document has no `"packages"` array --
    /// either the wrong file was pointed at, or it isn't an SBOM this crate
    /// (or a byte-compatible producer) generated.
    SpdxJsonMissingPackagesArray,
    /// A `packages[N]` entry is missing one of the required fields this
    /// crate's own [`render_spdx_json`] always writes.
    SpdxJsonPackageMissingField {
        index: usize,
        field: &'static str,
    },
    /// A `packages[N].primaryPackagePurpose` value isn't one of the three
    /// strings [`ComponentKind::as_str`] ever emits.
    SpdxJsonUnknownPackagePurpose {
        index: usize,
        value: String,
    },
    /// The input isn't well-formed JSON (or uses a JSON construct this
    /// crate's deliberately narrow reader doesn't support -- see the
    /// "Minimal JSON reading" module section for the supported subset).
    SpdxJsonMalformed {
        reason: String,
    },
}

impl fmt::Display for SbomError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SbomError::DependencyBlockMissingField { block_index, field } => write!(
                f,
                "[[dependency]] block #{block_index} is missing required field `{field}`"
            ),
            SbomError::DependencyBlockBadKind { block_index, value } => write!(
                f,
                "[[dependency]] block #{block_index} has kind = {value:?}, expected \"direct\" or \"transitive\""
            ),
            SbomError::AssetBlockMissingField { block_index, field } => write!(
                f,
                "[[asset]] block #{block_index} is missing required field `{field}`"
            ),
            SbomError::DuplicateDependency { name, version } => write!(
                f,
                "duplicate dependency record: {name} {version} appears twice in the manifest"
            ),
            SbomError::VendoredAssetMissingHash { id } => write!(
                f,
                "asset {id:?} is status = \"vendored\" but sha256 is still \"pending\" -- refusing to fabricate an SBOM checksum"
            ),
            SbomError::VendoredAssetMissingLicense { id } => write!(
                f,
                "asset {id:?} is status = \"vendored\" but licence_spdx is still \"pending\" -- refusing to fabricate an SBOM licence"
            ),
            SbomError::WorkspaceMembersNotFound => {
                write!(f, "no `[workspace]` members = [...] list found")
            }
            SbomError::SpdxJsonMissingPackagesArray => {
                write!(f, "SPDX JSON document has no top-level \"packages\" array")
            }
            SbomError::SpdxJsonPackageMissingField { index, field } => write!(
                f,
                "SPDX JSON packages[{index}] is missing required field {field:?}"
            ),
            SbomError::SpdxJsonUnknownPackagePurpose { index, value } => write!(
                f,
                "SPDX JSON packages[{index}].primaryPackagePurpose is {value:?}, expected one of \"workspace-crate\"/\"external-crate\"/\"vendored-asset\""
            ),
            SbomError::SpdxJsonMalformed { reason } => {
                write!(f, "SPDX JSON is malformed: {reason}")
            }
        }
    }
}

impl std::error::Error for SbomError {}

// ---------------------------------------------------------------------
// Minimal TOML-subset line scanning (see module doc for why hand-rolled)
// ---------------------------------------------------------------------

/// `  = "value" # trailing comment` -> Some("value"), for a line already
/// stripped of its leading key. Same shape as `license_gate.rs`'s own
/// `value_of` helper. Only ever called on fields verified (by inspection of
/// the two source files this crate reads) to contain no escaped quotes --
/// long free-text fields like `description`/`concern`/`upstream` are never
/// parsed by this crate for exactly that reason.
fn value_of(after_key: &str) -> Option<String> {
    let after_key = after_key.trim_start();
    let after_eq = after_key.strip_prefix('=')?.trim_start();
    let mut chars = after_eq.chars();
    if chars.next()? != '"' {
        return None;
    }
    let rest = chars.as_str();
    let end = rest.find('"')?;
    Some(rest[..end].to_string())
}

/// Strip a full-line or trailing `#` comment. Safe here because none of the
/// fields this crate parses ever contain a literal `#` (verified by
/// inspection, same reasoning `license_gate.rs::parse_deny_allow_list`
/// documents for its own comment-stripping).
fn strip_comment(line: &str) -> &str {
    match line.find('#') {
        Some(idx) => line[..idx].trim(),
        None => line.trim(),
    }
}

/// Parse every `[[dependency]]` block out of `specs/dependencies-v0.1.toml`
/// text. Order of the returned `Vec` matches the order blocks appear in the
/// file (callers needing deterministic *output* order sort separately --
/// see [`build_components`] -- this function's own job is faithful
/// extraction, not presentation order).
pub fn parse_dependency_manifest(text: &str) -> Result<Vec<DependencyRecord>, SbomError> {
    let mut out = Vec::new();
    let mut block_index = 0usize;
    let mut in_block = false;
    let mut name: Option<String> = None;
    let mut version: Option<String> = None;
    let mut license: Option<String> = None;
    let mut checksum: Option<String> = None;
    let mut kind_raw: Option<String> = None;

    // Returns `Ok(true)` when a real (non-empty) block was flushed --
    // callers use this to decide whether `block_index` should advance.
    // Without this, a naive unconditional post-header increment would
    // count the *first* `[[dependency]]` header's own no-op flush (nothing
    // accumulated yet) as "block 0 closed", mislabeling every real error
    // one block index too high (a one-block manifest with a missing field
    // would report `block_index: 1` instead of `0`).
    fn flush(
        block_index: usize,
        name: &mut Option<String>,
        version: &mut Option<String>,
        license: &mut Option<String>,
        checksum: &mut Option<String>,
        kind_raw: &mut Option<String>,
        out: &mut Vec<DependencyRecord>,
    ) -> Result<bool, SbomError> {
        if name.is_none() && version.is_none() && license.is_none() && kind_raw.is_none() {
            return Ok(false);
        }
        let n = name.take().ok_or(SbomError::DependencyBlockMissingField {
            block_index,
            field: "name",
        })?;
        let v = version
            .take()
            .ok_or(SbomError::DependencyBlockMissingField {
                block_index,
                field: "version",
            })?;
        let l = license
            .take()
            .ok_or(SbomError::DependencyBlockMissingField {
                block_index,
                field: "license",
            })?;
        let k_raw = kind_raw
            .take()
            .ok_or(SbomError::DependencyBlockMissingField {
                block_index,
                field: "kind",
            })?;
        let k = match k_raw.as_str() {
            "direct" => DependencyKind::Direct,
            "transitive" => DependencyKind::Transitive,
            _ => {
                return Err(SbomError::DependencyBlockBadKind {
                    block_index,
                    value: k_raw,
                })
            }
        };
        out.push(DependencyRecord {
            name: n,
            version: v,
            license: l,
            checksum: checksum.take(),
            kind: k,
        });
        Ok(true)
    }

    for raw in text.lines() {
        let line = strip_comment(raw);
        if line.is_empty() {
            continue;
        }
        if line == "[[dependency]]" {
            if flush(
                block_index,
                &mut name,
                &mut version,
                &mut license,
                &mut checksum,
                &mut kind_raw,
                &mut out,
            )? {
                block_index += 1;
            }
            in_block = true;
            continue;
        }
        if line.starts_with('[') {
            flush(
                block_index,
                &mut name,
                &mut version,
                &mut license,
                &mut checksum,
                &mut kind_raw,
                &mut out,
            )?;
            in_block = false;
            continue;
        }
        if !in_block {
            continue;
        }
        if let Some(rest) = line.strip_prefix("name") {
            if let Some(v) = value_of(rest) {
                name = Some(v);
                continue;
            }
        }
        if let Some(rest) = line.strip_prefix("version") {
            if let Some(v) = value_of(rest) {
                version = Some(v);
                continue;
            }
        }
        if let Some(rest) = line.strip_prefix("license") {
            if let Some(v) = value_of(rest) {
                license = Some(v);
                continue;
            }
        }
        if let Some(rest) = line.strip_prefix("checksum") {
            if let Some(v) = value_of(rest) {
                checksum = Some(v);
                continue;
            }
        }
        if let Some(rest) = line.strip_prefix("kind") {
            if let Some(v) = value_of(rest) {
                kind_raw = Some(v);
                continue;
            }
        }
    }
    flush(
        block_index,
        &mut name,
        &mut version,
        &mut license,
        &mut checksum,
        &mut kind_raw,
        &mut out,
    )?;
    Ok(out)
}

/// Parse every `[[asset]]` block out of `specs/assets.lock` text. Includes
/// blocks of every `status` (including `pending-*`) -- filtering to only
/// the ones that belong in a *shipped* SBOM is [`build_components`]'s job,
/// not this extraction function's.
pub fn parse_assets_lock(text: &str) -> Result<Vec<AssetRecord>, SbomError> {
    let mut out = Vec::new();
    let mut block_index = 0usize;
    let mut in_block = false;
    let mut id: Option<String> = None;
    let mut version: Option<String> = None;
    let mut sha256: Option<String> = None;
    let mut license_spdx: Option<String> = None;
    let mut status: Option<String> = None;

    // Same "did this flush actually close a real block" signal as
    // `parse_dependency_manifest`'s own `flush` -- see its doc comment for
    // why the increment at the call site must be conditional on this.
    fn flush(
        block_index: usize,
        id: &mut Option<String>,
        version: &mut Option<String>,
        sha256: &mut Option<String>,
        license_spdx: &mut Option<String>,
        status: &mut Option<String>,
        out: &mut Vec<AssetRecord>,
    ) -> Result<bool, SbomError> {
        if id.is_none() && version.is_none() && status.is_none() {
            return Ok(false);
        }
        let i = id.take().ok_or(SbomError::AssetBlockMissingField {
            block_index,
            field: "id",
        })?;
        let v = version.take().ok_or(SbomError::AssetBlockMissingField {
            block_index,
            field: "version",
        })?;
        let s = status.take().ok_or(SbomError::AssetBlockMissingField {
            block_index,
            field: "status",
        })?;
        let h = sha256.take().ok_or(SbomError::AssetBlockMissingField {
            block_index,
            field: "sha256",
        })?;
        let lic = license_spdx
            .take()
            .ok_or(SbomError::AssetBlockMissingField {
                block_index,
                field: "licence_spdx",
            })?;
        out.push(AssetRecord {
            id: i,
            version: v,
            sha256: h,
            license_spdx: lic,
            status: s,
        });
        Ok(true)
    }

    for raw in text.lines() {
        let line = strip_comment(raw);
        if line.is_empty() {
            continue;
        }
        if line == "[[asset]]" {
            if flush(
                block_index,
                &mut id,
                &mut version,
                &mut sha256,
                &mut license_spdx,
                &mut status,
                &mut out,
            )? {
                block_index += 1;
            }
            in_block = true;
            continue;
        }
        if line.starts_with('[') {
            flush(
                block_index,
                &mut id,
                &mut version,
                &mut sha256,
                &mut license_spdx,
                &mut status,
                &mut out,
            )?;
            in_block = false;
            continue;
        }
        if !in_block {
            continue;
        }
        if let Some(rest) = line.strip_prefix("id") {
            if let Some(v) = value_of(rest) {
                id = Some(v);
                continue;
            }
        }
        if let Some(rest) = line.strip_prefix("version") {
            if let Some(v) = value_of(rest) {
                version = Some(v);
                continue;
            }
        }
        if let Some(rest) = line.strip_prefix("sha256") {
            if let Some(v) = value_of(rest) {
                sha256 = Some(v);
                continue;
            }
        }
        if let Some(rest) = line.strip_prefix("licence_spdx") {
            if let Some(v) = value_of(rest) {
                license_spdx = Some(v);
                continue;
            }
        }
        if let Some(rest) = line.strip_prefix("status") {
            if let Some(v) = value_of(rest) {
                status = Some(v);
                continue;
            }
        }
    }
    flush(
        block_index,
        &mut id,
        &mut version,
        &mut sha256,
        &mut license_spdx,
        &mut status,
        &mut out,
    )?;
    Ok(out)
}

/// Parse the `[workspace] members = [...]` list from the root `Cargo.toml`
/// text. Handles the array spanning multiple lines (one member path per
/// line, as the real file is formatted) as well as a single-line array.
pub fn parse_workspace_members(text: &str) -> Result<Vec<String>, SbomError> {
    let mut out = Vec::new();
    let mut in_members = false;
    for raw in text.lines() {
        let line = strip_comment(raw);
        if line.is_empty() {
            continue;
        }
        if !in_members {
            if line.starts_with("members") && line.contains('=') {
                in_members = true;
            } else {
                continue;
            }
        }
        for tok in line.split(',') {
            let tok = tok
                .trim()
                .trim_start_matches("members")
                .trim_start()
                .trim_start_matches('=')
                .trim()
                .trim_start_matches('[')
                .trim_end_matches(']')
                .trim()
                .trim_matches('"');
            if !tok.is_empty() {
                out.push(tok.to_string());
            }
        }
        if line.contains(']') {
            break;
        }
    }
    if out.is_empty() {
        return Err(SbomError::WorkspaceMembersNotFound);
    }
    Ok(out)
}

/// Extract a single top-level `<field> = "value"` line's value from a
/// `.toml` text -- used for tiny scalar reads (a crate's own `name`, the
/// workspace's `version`/`license`) where a dedicated small helper is
/// clearer than threading state through the larger block-oriented parsers
/// above. Returns the *first* matching line, which is unambiguous for every
/// call site this crate has: a crate's `Cargo.toml` has exactly one
/// `name = "..."` line (under `[package]`; `[dependencies]` tables name
/// crates as keys, never as a `name = "..."` value line), and the
/// workspace root `Cargo.toml` has exactly one bare `version = "..."` /
/// `license = "..."` line (under `[workspace.package]`; every
/// `[workspace.dependencies]` entry is keyed by crate name instead, e.g.
/// `miniz_oxide = "=0.9.1"`, never by a literal `version`/`license` key).
pub fn parse_scalar_field(text: &str, field: &str) -> Option<String> {
    for raw in text.lines() {
        let line = strip_comment(raw);
        if let Some(rest) = line.strip_prefix(field) {
            if let Some(v) = value_of(rest) {
                return Some(v);
            }
        }
    }
    None
}

/// Extract a crate's own `name = "..."` from its `Cargo.toml` text.
pub fn parse_crate_name(cargo_toml_text: &str) -> Option<String> {
    parse_scalar_field(cargo_toml_text, "name")
}

// ---------------------------------------------------------------------
// Component model
// ---------------------------------------------------------------------

/// Grouping used to order the SBOM's `packages` array. Declaration order is
/// the sort order (`derive(Ord)` on a fieldless enum ranks variants by
/// declaration position): workspace crates first, then external crates,
/// then vendored assets -- mirroring the spec's own "Artifact matrix"
/// table's crates-then-assets grouping.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ComponentKind {
    WorkspaceCrate,
    ExternalCrate,
    VendoredAsset,
}

impl ComponentKind {
    fn as_str(self) -> &'static str {
        match self {
            ComponentKind::WorkspaceCrate => "workspace-crate",
            ComponentKind::ExternalCrate => "external-crate",
            ComponentKind::VendoredAsset => "vendored-asset",
        }
    }

    /// The exact inverse of [`ComponentKind::as_str`] -- used by
    /// [`parse_spdx_json`] to read a `primaryPackagePurpose` value back into
    /// its typed form. Any other string is `None`, never a silent default
    /// (a generated SBOM this crate didn't produce, or a hand-edited one,
    /// might carry a different value; guessing a kind would be exactly the
    /// "fabricated component" failure class this crate refuses elsewhere).
    fn from_str(s: &str) -> Option<Self> {
        match s {
            "workspace-crate" => Some(ComponentKind::WorkspaceCrate),
            "external-crate" => Some(ComponentKind::ExternalCrate),
            "vendored-asset" => Some(ComponentKind::VendoredAsset),
            _ => None,
        }
    }
}

/// One SBOM package entry, already validated (no "pending" placeholders on
/// anything that claims to be shipped).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Component {
    pub kind: ComponentKind,
    pub name: String,
    pub version: String,
    pub license: String,
    pub checksum_sha256: Option<String>,
}

/// Build the full, validated, deterministically-ordered component list from
/// the three parsed sources. `workspace_license` applies to every entry in
/// `workspace_crates` (every member crate declares `license.workspace =
/// true`, so they all share the root `Cargo.toml`'s one license string).
///
/// Two invariants enforced here (not by the parse functions above, which
/// only extract):
/// - **no silent overwrite by name alone**: dependency identity is the pair
///   (name, version), not name alone -- `specs/dependencies-v0.1.toml`
///   itself carries two different `miniz_oxide` versions (0.9.1 direct,
///   0.8.9 transitive via `png`/`flate2`) simultaneously, and both must
///   appear as distinct components, not one clobbering the other in an
///   intermediate map keyed by name only. An exact (name, version)
///   duplicate, by contrast, is a genuine manifest bug and is rejected.
/// - **no fabricated/placeholder component escapes into a "shipped"
///   list**: an asset whose own `status` is not exactly `"vendored"` (i.e.
///   still `pending-*`) is excluded, and a `"vendored"` asset whose
///   `sha256`/`licence_spdx` is still the literal string `"pending"` is a
///   validation error, not a silently-included lie.
pub fn build_components(
    workspace_crates: &[WorkspaceCrateRecord],
    workspace_license: &str,
    deps: &[DependencyRecord],
    assets: &[AssetRecord],
) -> Result<Vec<Component>, SbomError> {
    let mut components = Vec::new();

    for wc in workspace_crates {
        components.push(Component {
            kind: ComponentKind::WorkspaceCrate,
            name: wc.name.clone(),
            version: wc.version.clone(),
            license: workspace_license.to_string(),
            checksum_sha256: None,
        });
    }

    let mut seen_deps: BTreeMap<(String, String), ()> = BTreeMap::new();
    for dep in deps {
        let key = (dep.name.clone(), dep.version.clone());
        if seen_deps.insert(key, ()).is_some() {
            return Err(SbomError::DuplicateDependency {
                name: dep.name.clone(),
                version: dep.version.clone(),
            });
        }
        components.push(Component {
            kind: ComponentKind::ExternalCrate,
            name: dep.name.clone(),
            version: dep.version.clone(),
            license: dep.license.clone(),
            checksum_sha256: dep.checksum.clone(),
        });
    }

    for asset in assets {
        if asset.status != "vendored" {
            continue;
        }
        if asset.sha256 == "pending" || asset.sha256.is_empty() {
            return Err(SbomError::VendoredAssetMissingHash {
                id: asset.id.clone(),
            });
        }
        if asset.license_spdx == "pending" || asset.license_spdx.is_empty() {
            return Err(SbomError::VendoredAssetMissingLicense {
                id: asset.id.clone(),
            });
        }
        components.push(Component {
            kind: ComponentKind::VendoredAsset,
            name: asset.id.clone(),
            version: asset.version.clone(),
            license: asset.license_spdx.clone(),
            checksum_sha256: Some(asset.sha256.clone()),
        });
    }

    components.sort();
    Ok(components)
}

// ---------------------------------------------------------------------
// SPDX JSON rendering
// ---------------------------------------------------------------------

/// Document-level metadata not derivable from the component list itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SbomMeta {
    pub engine_version: String,
    /// ISO-8601 UTC timestamp. Callers derive this from `SOURCE_DATE_EPOCH`
    /// (REL-REQ-2) via [`epoch_seconds_to_iso8601_utc`], never from a wall
    /// clock read inside this crate (`SystemTime::now` is workspace-banned,
    /// `clippy.toml`'s own `disallowed-methods` entry, and a generated
    /// artifact's own supply-chain record should not depend on *when the
    /// generator happened to run* rather than on the pinned build input).
    pub created: String,
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

/// A component's SPDXID, unique per (kind, name, version). Non-alphanumeric
/// characters become `-` (SPDX identifiers are restricted to
/// `[A-Za-z0-9.-]`).
fn spdx_id(component: &Component) -> String {
    let mut id = format!(
        "SPDXRef-Package-{}-{}-{}",
        component.kind.as_str(),
        component.name,
        component.version
    );
    id = id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '.' || c == '-' {
                c
            } else {
                '-'
            }
        })
        .collect();
    id
}

/// Render an already-built (validated, sorted) component list as an
/// SPDX-2.3-shaped JSON document. This function performs no sorting or
/// validation of its own -- the `packages` array is emitted in exactly the
/// order `components` is given in, so [`build_components`]'s own sort is
/// what determines the document's package order, not this renderer.
pub fn render_spdx_json(components: &[Component], meta: &SbomMeta) -> String {
    let doc_name = format!("xenon-{}-sbom", meta.engine_version);
    let namespace = format!("https://xenon.dev/sbom/xenon-{}", meta.engine_version);

    let mut out = String::new();
    out.push_str("{\n");
    out.push_str("  \"spdxVersion\": \"SPDX-2.3\",\n");
    out.push_str("  \"dataLicense\": \"CC0-1.0\",\n");
    out.push_str("  \"SPDXID\": \"SPDXRef-DOCUMENT\",\n");
    out.push_str(&format!("  \"name\": \"{}\",\n", json_escape(&doc_name)));
    out.push_str(&format!(
        "  \"documentNamespace\": \"{}\",\n",
        json_escape(&namespace)
    ));
    out.push_str("  \"creationInfo\": {\n");
    out.push_str(&format!(
        "    \"created\": \"{}\",\n",
        json_escape(&meta.created)
    ));
    out.push_str("    \"creators\": [\"Tool: xenon-sbom-gen\"]\n");
    out.push_str("  },\n");
    out.push_str("  \"packages\": [\n");
    for (i, c) in components.iter().enumerate() {
        out.push_str("    {\n");
        out.push_str(&format!(
            "      \"SPDXID\": \"{}\",\n",
            json_escape(&spdx_id(c))
        ));
        out.push_str(&format!("      \"name\": \"{}\",\n", json_escape(&c.name)));
        out.push_str(&format!(
            "      \"versionInfo\": \"{}\",\n",
            json_escape(&c.version)
        ));
        out.push_str(&format!(
            "      \"licenseConcluded\": \"{}\",\n",
            json_escape(&c.license)
        ));
        out.push_str(&format!(
            "      \"primaryPackagePurpose\": \"{}\",\n",
            json_escape(c.kind.as_str())
        ));
        out.push_str("      \"downloadLocation\": \"NOASSERTION\"");
        if let Some(sum) = &c.checksum_sha256 {
            out.push_str(",\n      \"checksums\": [\n");
            out.push_str("        { \"algorithm\": \"SHA256\", \"checksumValue\": \"");
            out.push_str(&json_escape(sum));
            out.push_str("\" }\n");
            out.push_str("      ]\n");
        } else {
            out.push('\n');
        }
        out.push_str("    }");
        if i + 1 < components.len() {
            out.push(',');
        }
        out.push('\n');
    }
    out.push_str("  ]\n");
    out.push_str("}\n");
    out
}

// ---------------------------------------------------------------------
// Minimal JSON reading (closes the "diff two already-generated SBOM
// artifacts directly" gap -- see parse_spdx_json below)
// ---------------------------------------------------------------------

/// A parsed JSON value, restricted to the three constructs this crate's own
/// [`render_spdx_json`] ever emits (objects, arrays, strings). Same hand-
/// rolled posture as the TOML-subset scanner above and for the identical
/// reason (see the module doc): this crate only ever needs to read back a
/// document shape it fully controls -- either one it wrote itself, or
/// another `sbom-gen` binary's byte-compatible output -- never arbitrary
/// third-party JSON, so a real (whitespace-tolerant, escape-correct)
/// recursive-descent parser for exactly this subset is exact, not an
/// approximation, and pulling in `serde_json` for a release-tooling crate
/// would need its own dependency-intake note (REL-REQ-5) the same way a
/// TOML crate would. Numbers/booleans/`null` never appear in a document this
/// crate emits, so they are deliberately unsupported -- encountering one is
/// a named [`SbomError::SpdxJsonMalformed`], not a silent misparse.
#[derive(Debug, Clone, PartialEq)]
enum JsonValue {
    Object(Vec<(String, JsonValue)>),
    Array(Vec<JsonValue>),
    String(String),
}

impl JsonValue {
    fn as_array(&self) -> Option<&[JsonValue]> {
        match self {
            JsonValue::Array(items) => Some(items),
            _ => None,
        }
    }

    fn as_str(&self) -> Option<&str> {
        match self {
            JsonValue::String(s) => Some(s.as_str()),
            _ => None,
        }
    }

    /// Look up a field by key in an object value's *own* fields (no
    /// recursion into nested objects) -- `None` both when `self` isn't an
    /// object and when the key is simply absent, which is the distinction
    /// every call site in [`parse_spdx_json`] already turns into its own
    /// named error, so collapsing the two here loses no information.
    fn get(&self, key: &str) -> Option<&JsonValue> {
        match self {
            JsonValue::Object(fields) => fields.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
}

struct JsonCursor {
    chars: Vec<char>,
    pos: usize,
}

impl JsonCursor {
    fn new(text: &str) -> Self {
        JsonCursor {
            chars: text.chars().collect(),
            pos: 0,
        }
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn bump(&mut self) -> Option<char> {
        let c = self.peek();
        if c.is_some() {
            self.pos += 1;
        }
        c
    }

    fn skip_ws(&mut self) {
        while matches!(self.peek(), Some(c) if c.is_whitespace()) {
            self.pos += 1;
        }
    }

    fn err(&self, reason: impl Into<String>) -> SbomError {
        SbomError::SpdxJsonMalformed {
            reason: format!("{} (at char {})", reason.into(), self.pos),
        }
    }

    fn parse_value(&mut self) -> Result<JsonValue, SbomError> {
        self.skip_ws();
        match self.peek() {
            Some('{') => self.parse_object(),
            Some('[') => self.parse_array(),
            Some('"') => Ok(JsonValue::String(self.parse_string()?)),
            other => Err(self.err(format!("expected '{{', '[', or a string, found {other:?}"))),
        }
    }

    fn parse_object(&mut self) -> Result<JsonValue, SbomError> {
        self.bump(); // consume '{', guaranteed present by parse_value's dispatch
        let mut fields = Vec::new();
        self.skip_ws();
        if self.peek() == Some('}') {
            self.bump();
            return Ok(JsonValue::Object(fields));
        }
        loop {
            self.skip_ws();
            let key = self.parse_string()?;
            self.skip_ws();
            if self.bump() != Some(':') {
                return Err(self.err("expected ':' after object key"));
            }
            let value = self.parse_value()?;
            fields.push((key, value));
            self.skip_ws();
            match self.bump() {
                Some(',') => continue,
                Some('}') => break,
                other => {
                    return Err(self.err(format!("expected ',' or '}}' in object, found {other:?}")))
                }
            }
        }
        Ok(JsonValue::Object(fields))
    }

    fn parse_array(&mut self) -> Result<JsonValue, SbomError> {
        self.bump(); // consume '[', guaranteed present by parse_value's dispatch
        let mut items = Vec::new();
        self.skip_ws();
        if self.peek() == Some(']') {
            self.bump();
            return Ok(JsonValue::Array(items));
        }
        loop {
            items.push(self.parse_value()?);
            self.skip_ws();
            match self.bump() {
                Some(',') => continue,
                Some(']') => break,
                other => {
                    return Err(self.err(format!("expected ',' or ']' in array, found {other:?}")))
                }
            }
        }
        Ok(JsonValue::Array(items))
    }

    fn parse_string(&mut self) -> Result<String, SbomError> {
        self.skip_ws();
        if self.bump() != Some('"') {
            return Err(self.err("expected string starting with '\"'"));
        }
        let mut out = String::new();
        loop {
            match self.bump() {
                None => return Err(self.err("unterminated string")),
                Some('"') => break,
                Some('\\') => match self.bump() {
                    Some('"') => out.push('"'),
                    Some('\\') => out.push('\\'),
                    Some('/') => out.push('/'),
                    Some('n') => out.push('\n'),
                    Some('r') => out.push('\r'),
                    Some('t') => out.push('\t'),
                    Some('u') => {
                        let mut code = 0u32;
                        for _ in 0..4 {
                            let digit = self
                                .bump()
                                .and_then(|c| c.to_digit(16))
                                .ok_or_else(|| self.err("invalid \\u escape"))?;
                            code = code * 16 + digit;
                        }
                        out.push(char::from_u32(code).unwrap_or('\u{FFFD}'));
                    }
                    other => return Err(self.err(format!("invalid escape sequence {other:?}"))),
                },
                Some(c) => out.push(c),
            }
        }
        Ok(out)
    }
}

/// Parse an SPDX-2.3 JSON document previously produced by
/// [`render_spdx_json`] (this crate's own, or another `sbom-gen` build's
/// byte-compatible output) back into its component list, in the same order
/// the `packages` array carries them. This is the read half that lets
/// `sbom-gen diff` compare two already-generated SBOM artifacts directly --
/// e.g. the previous release's archived SBOM against the candidate
/// release's freshly generated one, exactly the comparison the spec
/// describes ("diffed against the previous release's SBOM in the release
/// record") -- instead of requiring the raw `dependencies-v0.1.toml` /
/// `assets.lock` snapshots both releases were generated from to still be
/// available side by side.
///
/// Unlike [`build_components`] (used by the manifest-snapshot path), this
/// function does *not* drop workspace-crate components -- a real generated
/// SBOM document necessarily contains them, and this function's job is
/// faithful round-trip extraction of whatever the document says, not
/// re-applying manifest-loading policy to an artifact that has already been
/// built.
pub fn parse_spdx_json(text: &str) -> Result<Vec<Component>, SbomError> {
    let mut cursor = JsonCursor::new(text);
    let doc = cursor.parse_value()?;
    let packages = doc
        .get("packages")
        .and_then(JsonValue::as_array)
        .ok_or(SbomError::SpdxJsonMissingPackagesArray)?;

    let mut out = Vec::with_capacity(packages.len());
    for (index, pkg) in packages.iter().enumerate() {
        let name = pkg
            .get("name")
            .and_then(JsonValue::as_str)
            .ok_or(SbomError::SpdxJsonPackageMissingField {
                index,
                field: "name",
            })?
            .to_string();
        let version = pkg
            .get("versionInfo")
            .and_then(JsonValue::as_str)
            .ok_or(SbomError::SpdxJsonPackageMissingField {
                index,
                field: "versionInfo",
            })?
            .to_string();
        let license = pkg
            .get("licenseConcluded")
            .and_then(JsonValue::as_str)
            .ok_or(SbomError::SpdxJsonPackageMissingField {
                index,
                field: "licenseConcluded",
            })?
            .to_string();
        let purpose_raw = pkg
            .get("primaryPackagePurpose")
            .and_then(JsonValue::as_str)
            .ok_or(SbomError::SpdxJsonPackageMissingField {
                index,
                field: "primaryPackagePurpose",
            })?;
        let kind = ComponentKind::from_str(purpose_raw).ok_or_else(|| {
            SbomError::SpdxJsonUnknownPackagePurpose {
                index,
                value: purpose_raw.to_string(),
            }
        })?;
        let checksum_sha256 = pkg
            .get("checksums")
            .and_then(JsonValue::as_array)
            .and_then(|arr| arr.first())
            .and_then(|c| c.get("checksumValue"))
            .and_then(JsonValue::as_str)
            .map(str::to_string);
        out.push(Component {
            kind,
            name,
            version,
            license,
            checksum_sha256,
        });
    }
    Ok(out)
}

// ---------------------------------------------------------------------
// Diff (REL-REQ-3 / "SBOM & signing detail": "diffed against the previous
// release's SBOM ... new components highlighted for the reviewer")
// ---------------------------------------------------------------------

/// A dependency name whose set of shipped (version, license, checksum)
/// tuples differs between the two component lists. Carries the *full* set
/// on each side (not a single before/after pair) because one name can
/// legitimately map to multiple simultaneous versions (the `miniz_oxide`
/// case above) -- collapsing to one pair per name would either crash on a
/// multi-version name or silently pick one arbitrary version, exactly the
/// "overwrite" failure class this crate's own tests must rule out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComponentChange {
    pub name: String,
    pub before: Vec<Component>,
    pub after: Vec<Component>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ComponentDiff {
    pub added: Vec<Component>,
    pub removed: Vec<Component>,
    pub changed: Vec<ComponentChange>,
}

/// Group a component slice by name, preserving each name's full (sorted)
/// set of components -- the multi-version-safe grouping [`diff_components`]
/// needs. `BTreeMap`, not `HashMap` (ARCH-REQ-18 determinism discipline,
/// `clippy.toml`'s own `disallowed-types` entry): the map is only ever
/// iterated in already-sorted key order, so this is not merely following
/// the rule by rote -- an unordered map here would make `diff_components`'s
/// own `added`/`removed` output order filesystem/hash-dependent.
fn group_by_name(components: &[Component]) -> BTreeMap<String, Vec<Component>> {
    let mut map: BTreeMap<String, Vec<Component>> = BTreeMap::new();
    for c in components {
        map.entry(c.name.clone()).or_default().push(c.clone());
    }
    for versions in map.values_mut() {
        versions.sort();
    }
    map
}

/// Compare two component lists (typically: the previous release's SBOM
/// components vs. the candidate release's). Names present only in `after`
/// are `added`; present only in `before` are `removed`; present in both but
/// with a different (version, license, checksum) set are `changed`. A name
/// with an identical set on both sides contributes nothing to the diff.
pub fn diff_components(before: &[Component], after: &[Component]) -> ComponentDiff {
    let before_map = group_by_name(before);
    let after_map = group_by_name(after);

    let mut diff = ComponentDiff::default();

    for (name, after_versions) in &after_map {
        match before_map.get(name) {
            None => diff.added.extend(after_versions.iter().cloned()),
            Some(before_versions) => {
                if before_versions != after_versions {
                    diff.changed.push(ComponentChange {
                        name: name.clone(),
                        before: before_versions.clone(),
                        after: after_versions.clone(),
                    });
                }
            }
        }
    }
    for (name, before_versions) in &before_map {
        if !after_map.contains_key(name) {
            diff.removed.extend(before_versions.iter().cloned());
        }
    }

    diff.added.sort();
    diff.removed.sort();
    diff.changed.sort_by(|a, b| a.name.cmp(&b.name));
    diff
}

/// Human-readable rendering of a [`ComponentDiff`], newest-relevant-first
/// (added, then removed, then changed) -- the shape a release-note reviewer
/// scans, per the spec's "new components highlighted for the reviewer".
pub fn render_diff_text(diff: &ComponentDiff) -> String {
    let mut out = String::new();
    if diff.added.is_empty() && diff.removed.is_empty() && diff.changed.is_empty() {
        out.push_str("no component changes\n");
        return out;
    }
    for c in &diff.added {
        out.push_str(&format!("+ {} {} ({})\n", c.name, c.version, c.license));
    }
    for c in &diff.removed {
        out.push_str(&format!("- {} {} ({})\n", c.name, c.version, c.license));
    }
    for change in &diff.changed {
        let before_versions: Vec<&str> = change.before.iter().map(|c| c.version.as_str()).collect();
        let after_versions: Vec<&str> = change.after.iter().map(|c| c.version.as_str()).collect();
        out.push_str(&format!(
            "~ {}: {:?} -> {:?}\n",
            change.name, before_versions, after_versions
        ));
    }
    out
}

// ---------------------------------------------------------------------
// SOURCE_DATE_EPOCH -> ISO-8601 UTC (REL-REQ-2)
// ---------------------------------------------------------------------

/// Convert Unix epoch seconds (as `SOURCE_DATE_EPOCH` supplies, REL-REQ-2)
/// to an ISO-8601 UTC timestamp (`YYYY-MM-DDTHH:MM:SSZ`), with pure integer
/// arithmetic -- no `std::time` call of any kind, so this is exactly as
/// deterministic for a fixed input as any other pure function in this
/// crate, unlike a `SystemTime::now()`-based formatter would be. Uses the
/// standard days-since-epoch civil-calendar algorithm (proleptic Gregorian,
/// correct for any `epoch_seconds >= 0` including leap years and
/// year/month rollovers).
pub fn epoch_seconds_to_iso8601_utc(epoch_seconds: i64) -> String {
    let days = epoch_seconds.div_euclid(86_400);
    let secs_of_day = epoch_seconds.rem_euclid(86_400);
    let hour = secs_of_day / 3600;
    let minute = (secs_of_day % 3600) / 60;
    let second = secs_of_day % 60;

    let (year, month, day) = civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

/// Howard Hinnant's `civil_from_days` algorithm (public-domain, widely
/// republished arithmetic; this is an independent reimplementation from the
/// well-known formula, not copied prose): days-since-1970-01-01 -> proleptic
/// Gregorian (year, month, day).
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64; // [0, 146096]
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365; // [0, 399]
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // [0, 365]
    let mp = (5 * doy + 2) / 153; // [0, 11]
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32; // [1, 31]
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32; // [1, 12]
    let year = if m <= 2 { y + 1 } else { y };
    (year, m, d)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    // ---------------- parse_dependency_manifest ----------------

    #[test]
    fn parses_direct_and_transitive_rows_preserving_order() {
        let text = r#"
[[dependency]]
name = "quick-xml"
version = "0.41.0"
checksum = "abc123"
license = "MIT"
kind = "direct"
used_by = ["xenon-xml"]

[[dependency]]
name = "memchr"
version = "2.8.3"
checksum = "def456"
license = "Unlicense OR MIT"
kind = "transitive"
used_by = ["quick-xml"]
"#;
        let recs = parse_dependency_manifest(text).unwrap();
        assert_eq!(recs.len(), 2);
        // ORDER: first row parsed must be quick-xml, not memchr -- a
        // sort-by-name bug in the parser itself (as opposed to in
        // build_components, whose own sort is intentional) would still
        // pass a "contains both" check but fail this ordering check.
        assert_eq!(recs[0].name, "quick-xml");
        assert_eq!(recs[0].kind, DependencyKind::Direct);
        assert_eq!(recs[0].checksum.as_deref(), Some("abc123"));
        assert_eq!(recs[1].name, "memchr");
        assert_eq!(recs[1].kind, DependencyKind::Transitive);
    }

    #[test]
    fn missing_required_field_is_a_named_error_not_a_panic_or_silent_skip() {
        let text =
            "[[dependency]]\nname = \"quick-xml\"\nversion = \"0.41.0\"\nkind = \"direct\"\n";
        let err = parse_dependency_manifest(text).unwrap_err();
        assert_eq!(
            err,
            SbomError::DependencyBlockMissingField {
                block_index: 0,
                field: "license",
            }
        );
    }

    #[test]
    fn unrecognized_kind_value_is_rejected() {
        let text = "[[dependency]]\nname = \"x\"\nversion = \"1.0\"\nlicense = \"MIT\"\nkind = \"maybe\"\n";
        let err = parse_dependency_manifest(text).unwrap_err();
        assert_eq!(
            err,
            SbomError::DependencyBlockBadKind {
                block_index: 0,
                value: "maybe".to_string(),
            }
        );
    }

    #[test]
    fn a_real_dependencies_manifest_snippet_with_no_checksum_field_absent_parses_fine() {
        // Some real rows in specs/dependencies-v0.1.toml order checksum
        // before license; this fixture omits checksum entirely to prove it
        // is genuinely optional (unlike name/version/license/kind).
        let text = "[[dependency]]\nname = \"x\"\nversion = \"1.0\"\nlicense = \"MIT\"\nkind = \"direct\"\n";
        let recs = parse_dependency_manifest(text).unwrap();
        assert_eq!(recs[0].checksum, None);
    }

    // ---------------- parse_assets_lock ----------------

    #[test]
    fn parses_vendored_and_pending_assets_alike_leaving_filtering_to_build_components() {
        let text = r#"
[[asset]]
id = "bundled-font-carlito-regular"
kind = "font-file"
version = "2026-07-29"
sha256 = "f6418f70"
licence_spdx = "OFL-1.1"
status = "vendored"

[[asset]]
id = "presetShapeDefinitions"
kind = "geometry-data"
version = "pending"
sha256 = "pending"
licence_spdx = "pending"
status = "pending-vendor"
"#;
        let recs = parse_assets_lock(text).unwrap();
        assert_eq!(recs.len(), 2);
        assert_eq!(recs[0].id, "bundled-font-carlito-regular");
        assert_eq!(recs[0].status, "vendored");
        assert_eq!(recs[1].status, "pending-vendor");
    }

    #[test]
    fn asset_block_missing_sha256_is_a_named_error() {
        let text =
            "[[asset]]\nid = \"x\"\nversion = \"1\"\nlicence_spdx = \"MIT\"\nstatus = \"vendored\"\n";
        let err = parse_assets_lock(text).unwrap_err();
        assert_eq!(
            err,
            SbomError::AssetBlockMissingField {
                block_index: 0,
                field: "sha256",
            }
        );
    }

    // ---------------- parse_workspace_members / parse_crate_name ----------------

    #[test]
    fn parses_multiline_workspace_members_list_in_order() {
        let text = "[workspace]\nmembers = [\n    \"crates/xenon-opc\",\n    \"crates/xenon-xml\",\n    \"tools/changelog-lint\",\n]\n";
        let members = parse_workspace_members(text).unwrap();
        assert_eq!(
            members,
            vec![
                "crates/xenon-opc",
                "crates/xenon-xml",
                "tools/changelog-lint"
            ]
        );
    }

    #[test]
    fn parse_crate_name_reads_the_package_name_not_a_dependency_key() {
        let text = "[package]\nname = \"xenon-core\"\nversion.workspace = true\n\n[dependencies]\nxenon-model = { path = \"../xenon-model\" }\n";
        assert_eq!(parse_crate_name(text).as_deref(), Some("xenon-core"));
    }

    #[test]
    fn parse_scalar_field_reads_workspace_version_and_license_not_a_pinned_dependency_line() {
        let text = "[workspace.package]\nversion = \"0.1.0\"\nedition = \"2021\"\nlicense = \"Apache-2.0\"\npublish = false\n\n[workspace.dependencies]\nminiz_oxide = \"=0.9.1\" # not a `version = ` line\n";
        assert_eq!(
            parse_scalar_field(text, "version").as_deref(),
            Some("0.1.0")
        );
        assert_eq!(
            parse_scalar_field(text, "license").as_deref(),
            Some("Apache-2.0")
        );
    }

    // ---------------- build_components: ordering ----------------

    #[test]
    fn components_are_grouped_workspace_then_external_then_asset_and_sorted_by_name_within_group() {
        let ws = vec![
            WorkspaceCrateRecord {
                name: "xenon-xml".to_string(),
                version: "0.1.0".to_string(),
            },
            WorkspaceCrateRecord {
                name: "xenon-core".to_string(),
                version: "0.1.0".to_string(),
            },
        ];
        let deps = vec![
            DependencyRecord {
                name: "quick-xml".to_string(),
                version: "0.41.0".to_string(),
                license: "MIT".to_string(),
                checksum: None,
                kind: DependencyKind::Direct,
            },
            DependencyRecord {
                name: "memchr".to_string(),
                version: "2.8.3".to_string(),
                license: "MIT".to_string(),
                checksum: None,
                kind: DependencyKind::Transitive,
            },
        ];
        let assets = vec![AssetRecord {
            id: "bundled-font-carlito-regular".to_string(),
            version: "2026-07-29".to_string(),
            sha256: "f6418f70".to_string(),
            license_spdx: "OFL-1.1".to_string(),
            status: "vendored".to_string(),
        }];
        let components = build_components(&ws, "Apache-2.0", &deps, &assets).unwrap();
        let names: Vec<&str> = components.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(
            names,
            vec![
                "xenon-core",
                "xenon-xml",
                "memchr",
                "quick-xml",
                "bundled-font-carlito-regular",
            ],
            "expected workspace crates (alpha), then external crates (alpha), then assets"
        );
    }

    // ---------------- build_components: overwrite-safety (same name, different version) ----------------

    /// OVERWRITE: `specs/dependencies-v0.1.toml` genuinely carries two
    /// `miniz_oxide` rows at different versions simultaneously (0.9.1
    /// direct, 0.8.9 transitive via png/flate2). A dedup keyed by name
    /// alone would silently drop one; both must survive into the component
    /// list.
    #[test]
    fn two_different_versions_of_the_same_dependency_name_both_survive() {
        let deps = vec![
            DependencyRecord {
                name: "miniz_oxide".to_string(),
                version: "0.9.1".to_string(),
                license: "MIT OR Zlib OR Apache-2.0".to_string(),
                checksum: Some("aaa".to_string()),
                kind: DependencyKind::Direct,
            },
            DependencyRecord {
                name: "miniz_oxide".to_string(),
                version: "0.8.9".to_string(),
                license: "MIT OR Zlib OR Apache-2.0".to_string(),
                checksum: Some("bbb".to_string()),
                kind: DependencyKind::Transitive,
            },
        ];
        let components = build_components(&[], "Apache-2.0", &deps, &[]).unwrap();
        assert_eq!(
            components.len(),
            2,
            "both versions must survive: {components:?}"
        );
        let versions: Vec<&str> = components.iter().map(|c| c.version.as_str()).collect();
        assert_eq!(versions, vec!["0.8.9", "0.9.1"]); // sorted
    }

    #[test]
    fn an_exact_duplicate_name_and_version_pair_is_a_rejected_manifest_bug() {
        let deps = vec![
            DependencyRecord {
                name: "quick-xml".to_string(),
                version: "0.41.0".to_string(),
                license: "MIT".to_string(),
                checksum: None,
                kind: DependencyKind::Direct,
            },
            DependencyRecord {
                name: "quick-xml".to_string(),
                version: "0.41.0".to_string(),
                license: "MIT".to_string(),
                checksum: None,
                kind: DependencyKind::Direct,
            },
        ];
        let err = build_components(&[], "Apache-2.0", &deps, &[]).unwrap_err();
        assert_eq!(
            err,
            SbomError::DuplicateDependency {
                name: "quick-xml".to_string(),
                version: "0.41.0".to_string(),
            }
        );
    }

    // ---------------- build_components: pending-asset honesty ----------------

    #[test]
    fn pending_status_assets_are_excluded_from_the_shipped_component_list() {
        let assets = vec![AssetRecord {
            id: "presetShapeDefinitions".to_string(),
            version: "pending".to_string(),
            sha256: "pending".to_string(),
            license_spdx: "pending".to_string(),
            status: "pending-vendor".to_string(),
        }];
        let components = build_components(&[], "Apache-2.0", &[], &assets).unwrap();
        assert!(
            components.is_empty(),
            "a pending-vendor asset must not appear in the SBOM: {components:?}"
        );
    }

    #[test]
    fn a_vendored_asset_with_a_still_pending_hash_is_a_validation_error_not_a_fabricated_entry() {
        let assets = vec![AssetRecord {
            id: "bundled-fonts".to_string(),
            version: "pending".to_string(),
            sha256: "pending".to_string(),
            license_spdx: "OFL-1.1".to_string(),
            status: "vendored".to_string(), // inconsistent: vendored but no real hash
        }];
        let err = build_components(&[], "Apache-2.0", &[], &assets).unwrap_err();
        assert_eq!(
            err,
            SbomError::VendoredAssetMissingHash {
                id: "bundled-fonts".to_string(),
            }
        );
    }

    // ---------------- render_spdx_json ----------------

    #[test]
    fn rendered_json_preserves_the_given_component_order_and_includes_checksums_when_present() {
        let components = vec![
            Component {
                kind: ComponentKind::VendoredAsset,
                name: "bundled-font-carlito-regular".to_string(),
                version: "2026-07-29".to_string(),
                license: "OFL-1.1".to_string(),
                checksum_sha256: Some("f6418f70".to_string()),
            },
            Component {
                kind: ComponentKind::WorkspaceCrate,
                name: "xenon-core".to_string(),
                version: "0.1.0".to_string(),
                license: "Apache-2.0".to_string(),
                checksum_sha256: None,
            },
        ];
        let meta = SbomMeta {
            engine_version: "0.1.0".to_string(),
            created: "1970-01-01T00:00:00Z".to_string(),
        };
        let json = render_spdx_json(&components, &meta);
        let asset_pos = json.find("bundled-font-carlito-regular").unwrap();
        let crate_pos = json.find("xenon-core").unwrap();
        assert!(
            asset_pos < crate_pos,
            "packages array must preserve input order (asset first here), got:\n{json}"
        );
        assert!(json.contains("\"checksumValue\": \"f6418f70\""));
        assert!(!json.contains("xenon-core\",\n      \"versionInfo\": \"0.1.0\",\n      \"licenseConcluded\": \"Apache-2.0\",\n      \"primaryPackagePurpose\": \"workspace-crate\",\n      \"downloadLocation\": \"NOASSERTION\",\n      \"checksums\""),
            "the checksum-less workspace crate must not grow a checksums array");
    }

    #[test]
    fn rendering_is_a_pure_function_of_its_inputs() {
        let components = vec![Component {
            kind: ComponentKind::ExternalCrate,
            name: "quick-xml".to_string(),
            version: "0.41.0".to_string(),
            license: "MIT".to_string(),
            checksum_sha256: Some("abc".to_string()),
        }];
        let meta = SbomMeta {
            engine_version: "0.1.0".to_string(),
            created: "1970-01-01T00:00:00Z".to_string(),
        };
        assert_eq!(
            render_spdx_json(&components, &meta),
            render_spdx_json(&components, &meta)
        );
    }

    // ---------------- parse_spdx_json ----------------

    /// ROUND-TRIP/STRUCTURE: rendering a component list then parsing it back
    /// must reproduce the exact same list, in the exact same order --
    /// including a checksum-bearing component AND a checksum-less one, so
    /// the `Option<String>` distinction survives the round trip too (a bug
    /// that always produced `Some("")` instead of `None`, or vice versa,
    /// would slip past a check that only ever used one checksum shape).
    #[test]
    fn parse_spdx_json_round_trips_render_spdx_json_exactly_preserving_order_and_checksums() {
        let components = vec![
            Component {
                kind: ComponentKind::WorkspaceCrate,
                name: "xenon-core".to_string(),
                version: "0.1.0".to_string(),
                license: "Apache-2.0".to_string(),
                checksum_sha256: None,
            },
            Component {
                kind: ComponentKind::ExternalCrate,
                name: "quick-xml".to_string(),
                version: "0.41.0".to_string(),
                license: "MIT".to_string(),
                checksum_sha256: Some("abc123".to_string()),
            },
            Component {
                kind: ComponentKind::VendoredAsset,
                name: "bundled-font-carlito-regular".to_string(),
                version: "2026-07-29".to_string(),
                license: "OFL-1.1".to_string(),
                checksum_sha256: Some("f6418f70".to_string()),
            },
        ];
        let meta = SbomMeta {
            engine_version: "0.1.0".to_string(),
            created: "1970-01-01T00:00:00Z".to_string(),
        };
        let json = render_spdx_json(&components, &meta);
        let parsed = parse_spdx_json(&json).unwrap();
        assert_eq!(
            parsed, components,
            "parse_spdx_json(render_spdx_json(x)) must equal x, including order"
        );
    }

    #[test]
    fn parse_spdx_json_rejects_a_document_with_no_packages_array() {
        let err = parse_spdx_json("{\"spdxVersion\": \"SPDX-2.3\"}").unwrap_err();
        assert_eq!(err, SbomError::SpdxJsonMissingPackagesArray);
    }

    #[test]
    fn parse_spdx_json_rejects_a_package_missing_a_required_field_by_name_not_a_panic() {
        let text = r#"{"packages": [{"name": "x", "versionInfo": "1.0", "primaryPackagePurpose": "external-crate", "downloadLocation": "NOASSERTION"}]}"#;
        let err = parse_spdx_json(text).unwrap_err();
        assert_eq!(
            err,
            SbomError::SpdxJsonPackageMissingField {
                index: 0,
                field: "licenseConcluded",
            }
        );
    }

    #[test]
    fn parse_spdx_json_rejects_an_unrecognized_primary_package_purpose() {
        let text = r#"{"packages": [{"name": "x", "versionInfo": "1.0", "licenseConcluded": "MIT", "primaryPackagePurpose": "mystery-kind"}]}"#;
        let err = parse_spdx_json(text).unwrap_err();
        assert_eq!(
            err,
            SbomError::SpdxJsonUnknownPackagePurpose {
                index: 0,
                value: "mystery-kind".to_string(),
            }
        );
    }

    #[test]
    fn parse_spdx_json_rejects_truncated_json_as_a_named_error_not_a_panic() {
        let err = parse_spdx_json(r#"{"packages": [{"name": "x""#).unwrap_err();
        assert!(
            matches!(err, SbomError::SpdxJsonMalformed { .. }),
            "{err:?}"
        );
    }

    /// The renderer's own `json_escape` turns a literal `"` into `\"` -- a
    /// parser that didn't handle the escape would either stop the string
    /// early or refuse the document. Proves the reader and writer agree on
    /// escaping, not just on the happy-path unescaped fields every other
    /// test here uses.
    #[test]
    fn parse_spdx_json_handles_escaped_quotes_in_a_field_value() {
        let components = vec![Component {
            kind: ComponentKind::ExternalCrate,
            name: "weird\"name".to_string(),
            version: "1.0".to_string(),
            license: "MIT".to_string(),
            checksum_sha256: None,
        }];
        let meta = SbomMeta {
            engine_version: "0.1.0".to_string(),
            created: "1970-01-01T00:00:00Z".to_string(),
        };
        let json = render_spdx_json(&components, &meta);
        let parsed = parse_spdx_json(&json).unwrap();
        assert_eq!(parsed[0].name, "weird\"name");
    }

    /// OVERWRITE, end-to-end through the JSON path: diffing two *parsed*
    /// SBOM documents (not raw manifest snapshots) must still catch a
    /// version bump on an existing dependency, not just report it as
    /// unchanged because the two `Component`s came from JSON parsing this
    /// time rather than TOML/lock parsing.
    #[test]
    fn diffing_two_parsed_spdx_documents_still_catches_a_version_change() {
        let before_components = vec![Component {
            kind: ComponentKind::ExternalCrate,
            name: "png".to_string(),
            version: "0.18.0".to_string(),
            license: "MIT OR Apache-2.0".to_string(),
            checksum_sha256: Some("aaaa".to_string()),
        }];
        let after_components = vec![Component {
            kind: ComponentKind::ExternalCrate,
            name: "png".to_string(),
            version: "0.18.1".to_string(),
            license: "MIT OR Apache-2.0".to_string(),
            checksum_sha256: Some("bbbb".to_string()),
        }];
        let meta = SbomMeta {
            engine_version: "0.1.0".to_string(),
            created: "1970-01-01T00:00:00Z".to_string(),
        };
        let before_json = render_spdx_json(&before_components, &meta);
        let after_json = render_spdx_json(&after_components, &meta);
        let before = parse_spdx_json(&before_json).unwrap();
        let after = parse_spdx_json(&after_json).unwrap();
        let diff = diff_components(&before, &after);
        assert_eq!(diff.changed.len(), 1);
        assert_eq!(diff.changed[0].name, "png");
        assert_eq!(diff.changed[0].before[0].version, "0.18.0");
        assert_eq!(diff.changed[0].after[0].version, "0.18.1");
    }

    // ---------------- diff_components ----------------

    #[test]
    fn a_brand_new_dependency_name_is_reported_as_added() {
        let before: Vec<Component> = vec![];
        let after = vec![Component {
            kind: ComponentKind::ExternalCrate,
            name: "tracing".to_string(),
            version: "0.1.44".to_string(),
            license: "MIT".to_string(),
            checksum_sha256: Some("xyz".to_string()),
        }];
        let diff = diff_components(&before, &after);
        assert_eq!(diff.added.len(), 1);
        assert_eq!(diff.added[0].name, "tracing");
        assert!(diff.removed.is_empty());
        assert!(diff.changed.is_empty());
    }

    #[test]
    fn a_dropped_dependency_name_is_reported_as_removed() {
        let before = vec![Component {
            kind: ComponentKind::ExternalCrate,
            name: "old-crate".to_string(),
            version: "1.0.0".to_string(),
            license: "MIT".to_string(),
            checksum_sha256: None,
        }];
        let after: Vec<Component> = vec![];
        let diff = diff_components(&before, &after);
        assert_eq!(diff.removed.len(), 1);
        assert!(diff.added.is_empty());
    }

    #[test]
    fn a_version_bump_for_the_same_name_is_changed_not_silently_treated_as_unchanged() {
        let before = vec![Component {
            kind: ComponentKind::ExternalCrate,
            name: "png".to_string(),
            version: "0.18.0".to_string(),
            license: "MIT OR Apache-2.0".to_string(),
            checksum_sha256: Some("old".to_string()),
        }];
        let after = vec![Component {
            kind: ComponentKind::ExternalCrate,
            name: "png".to_string(),
            version: "0.18.1".to_string(),
            license: "MIT OR Apache-2.0".to_string(),
            checksum_sha256: Some("new".to_string()),
        }];
        let diff = diff_components(&before, &after);
        assert_eq!(diff.changed.len(), 1);
        assert_eq!(diff.changed[0].name, "png");
        assert_eq!(diff.changed[0].before[0].version, "0.18.0");
        assert_eq!(diff.changed[0].after[0].version, "0.18.1");
    }

    /// OVERWRITE (diff-side): a name with TWO simultaneous versions on both
    /// sides, identical sets, must be reported as unchanged. A diff
    /// implementation that grouped by name into a single `Component`
    /// (instead of a `Vec<Component>`) would keep only one of the two
    /// versions per side (whichever the map insert happened to overwrite
    /// last) and could easily misreport this as `changed` depending on
    /// which version survived the clobber on each side.
    #[test]
    fn a_multi_version_name_unchanged_on_both_sides_is_not_misreported_as_changed() {
        let mk = |version: &str| Component {
            kind: ComponentKind::ExternalCrate,
            name: "miniz_oxide".to_string(),
            version: version.to_string(),
            license: "MIT OR Zlib OR Apache-2.0".to_string(),
            checksum_sha256: Some(format!("sum-{version}")),
        };
        let before = vec![mk("0.9.1"), mk("0.8.9")];
        let after = vec![mk("0.8.9"), mk("0.9.1")]; // same set, different input order
        let diff = diff_components(&before, &after);
        assert!(
            diff.changed.is_empty() && diff.added.is_empty() && diff.removed.is_empty(),
            "identical multi-version sets must diff to nothing, got {diff:?}"
        );
    }

    /// OVERWRITE (diff-side), the mutating half of the above: dropping just
    /// ONE of two simultaneous versions must show up as `changed` with the
    /// full before-set and the full (now smaller) after-set -- not as a
    /// no-op (which a name-keyed-not-version-keyed comparison could
    /// produce if it only ever compared "a" representative version).
    #[test]
    fn losing_one_of_two_simultaneous_versions_is_reported_as_changed_with_full_sets() {
        let mk = |version: &str| Component {
            kind: ComponentKind::ExternalCrate,
            name: "miniz_oxide".to_string(),
            version: version.to_string(),
            license: "MIT OR Zlib OR Apache-2.0".to_string(),
            checksum_sha256: Some(format!("sum-{version}")),
        };
        let before = vec![mk("0.9.1"), mk("0.8.9")];
        let after = vec![mk("0.9.1")];
        let diff = diff_components(&before, &after);
        assert_eq!(diff.changed.len(), 1);
        assert_eq!(diff.changed[0].before.len(), 2);
        assert_eq!(diff.changed[0].after.len(), 1);
    }

    #[test]
    fn render_diff_text_lists_added_before_removed_before_changed() {
        let diff = ComponentDiff {
            added: vec![Component {
                kind: ComponentKind::ExternalCrate,
                name: "new-crate".to_string(),
                version: "1.0.0".to_string(),
                license: "MIT".to_string(),
                checksum_sha256: None,
            }],
            removed: vec![Component {
                kind: ComponentKind::ExternalCrate,
                name: "old-crate".to_string(),
                version: "1.0.0".to_string(),
                license: "MIT".to_string(),
                checksum_sha256: None,
            }],
            changed: vec![ComponentChange {
                name: "changed-crate".to_string(),
                before: vec![Component {
                    kind: ComponentKind::ExternalCrate,
                    name: "changed-crate".to_string(),
                    version: "1.0.0".to_string(),
                    license: "MIT".to_string(),
                    checksum_sha256: None,
                }],
                after: vec![Component {
                    kind: ComponentKind::ExternalCrate,
                    name: "changed-crate".to_string(),
                    version: "2.0.0".to_string(),
                    license: "MIT".to_string(),
                    checksum_sha256: None,
                }],
            }],
        };
        let text = render_diff_text(&diff);
        let added_pos = text.find("new-crate").unwrap();
        let removed_pos = text.find("old-crate").unwrap();
        let changed_pos = text.find("changed-crate").unwrap();
        assert!(
            added_pos < removed_pos && removed_pos < changed_pos,
            "{text}"
        );
    }

    #[test]
    fn no_changes_at_all_renders_the_explicit_no_change_line() {
        let diff = ComponentDiff::default();
        assert_eq!(render_diff_text(&diff), "no component changes\n");
    }

    // ---------------- epoch_seconds_to_iso8601_utc ----------------

    #[test]
    fn epoch_zero_is_the_unix_epoch() {
        assert_eq!(epoch_seconds_to_iso8601_utc(0), "1970-01-01T00:00:00Z");
    }

    #[test]
    fn handles_a_known_leap_day() {
        // 2000-02-29T00:00:00Z = 951782400
        assert_eq!(
            epoch_seconds_to_iso8601_utc(951_782_400),
            "2000-02-29T00:00:00Z"
        );
    }

    /// STRUCTURE/rollover: one second before a year boundary must not leak
    /// into the wrong year OR the wrong month/day -- an off-by-one in the
    /// days/seconds split would show up exactly here.
    #[test]
    fn rolls_over_year_month_and_day_together_at_a_year_boundary() {
        // 2024-12-31T23:59:59Z = 1735689599 ; +1s = 2025-01-01T00:00:00Z
        assert_eq!(
            epoch_seconds_to_iso8601_utc(1_735_689_599),
            "2024-12-31T23:59:59Z"
        );
        assert_eq!(
            epoch_seconds_to_iso8601_utc(1_735_689_600),
            "2025-01-01T00:00:00Z"
        );
    }
}
