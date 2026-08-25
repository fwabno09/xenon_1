//! IO-A4 step 5's own model: "Compare content-type map and relationship
//! edge sets; deltas classified likewise" (SPEC-03 §"Algorithm IO-A4").
//! `ContentTypeMap`/`RelEdge` are named types in SPEC-03's own data-
//! structures table (`ContentTypeMap` = "defaults + overrides", `RelEdge`
//! = "{source, id, type_uri, target, mode}"), but the crate that owns them
//! today (`xenon_model::content_types`/`xenon_model::rels`) sits one layer
//! above `xenon-opc` — ARCH-REQ-1's edge set (`crates/xenon-core/tests/
//! layer_check.rs`) gives `xenon-opc` **zero** allowed internal-crate
//! edges, `xenon-model -> xenon-opc` being the only direction that DAG
//! permits. `xenon-opc` also carries no external XML-parsing dependency of
//! its own: `quick-xml`'s dep-intake (docs/decisions/
//! dep-intake-001-inflate-xml.md) is scoped to `xenon-xml` alone ("Still
//! zero-dependency: every other workspace crate" — that note's own words),
//! and adding a new one is a fresh ARCH-REQ-9/18 intake this change does
//! not attempt.
//!
//! So this module is a second, independent, self-contained reader —
//! `xenon-opc`-only, reusing none of `xenon_model`'s types or `xenon-xml`'s
//! event parser — narrowed to exactly the two flat, attribute-only element
//! shapes `[Content_Types].xml` and any `*.rels` part ever contain:
//! `<Default Extension=… ContentType=…/>` / `<Override PartName=…
//! ContentType=…/>` rows, and `<Relationship Id=… Type=… Target=…
//! [TargetMode=…]/>` rows. It is deliberately not a general XML parser —
//! no nested content, no namespace resolution beyond prefix-stripping
//! (`local_name`, the same "bytes after the last `:`" rule
//! `xenon_model::content_types::local_name` uses), no schema validation.
//! Malformed input never panics or infinite-loops (IO-REQ-15's "never
//! silently crash" posture, held here at the parser's own scan loop:
//! every branch that does not find well-formed syntax still advances the
//! cursor before continuing).
//!
//! [`crate::package_loss`] is this module's only caller: when a common
//! `[Content_Types].xml`/`*.rels` part's bytes differ between input and
//! output, it parses both sides with this module and diffs the row sets
//! (added / removed / renamed, "classified likewise" to the whole-part
//! case) instead of only recording a raw byte delta — the semantic
//! upgrade IO-A4 step 5 asks for. If either side fails to parse as the
//! expected root element, or the row-level diff comes back empty despite
//! the bytes differing (some byte difference this row model does not
//! explain — whitespace-insignificant reformatting through to something
//! genuinely unanticipated), the caller falls back to the plain byte-level
//! finding rather than silently reporting nothing: a delta this module
//! cannot explain must never disappear.
//!
//! **SEC-REQ-1 resource ceilings.** Being an independent scanner (line 17
//! above), this module never runs behind `xenon_xml::guard`'s SEC-REQ-2
//! gate — a hostile `[Content_Types].xml`/`*.rels` part reaches this
//! module's row loops and [`diff_defaults`]/[`diff_overrides`]/
//! [`diff_relationships`]'s own worst-case $O(n^2)$ rename-pairing loop
//! completely unguarded unless this module bounds it itself. It does, at
//! [`MAX_CT_ENTRIES`] / [`MAX_RELS_PER_PART`] (SPEC-14 "Ceiling
//! quick-reference": `max_ct_entries` / `max_rels`, both 65,536) — a
//! breach degrades through the exact same "fall back to raw byte diff"
//! `None` contract as an unparseable part, never unbounded work (SEC-REQ-1,
//! SEC-REQ-7).

/// One `<Default Extension="…" ContentType="…"/>` row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DefaultRow {
    pub extension: String,
    pub content_type: String,
}

/// One `<Override PartName="…" ContentType="…"/>` row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OverrideRow {
    pub part_name: String,
    pub content_type: String,
}

/// `[Content_Types].xml`'s two row kinds, file order, mirroring SPEC-03's
/// `ContentTypeMap` shape ("defaults + overrides") — independently
/// reimplemented here rather than reused, per this module's own doc
/// comment.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ContentTypeRows {
    pub defaults: Vec<DefaultRow>,
    pub overrides: Vec<OverrideRow>,
}

/// One `<Relationship Id="…" Type="…" Target="…" [TargetMode="…"]/>` row,
/// mirroring SPEC-03's `RelEdge` fields minus `source` — the owning part
/// is not recorded on the row itself here (the caller already knows it: it
/// is the `.rels` part's own name it read the row set from), matching the
/// existing convention `crate::changeset::ChangeSet::record_rel_added`
/// already uses (its own `part` parameter is the `.rels` part's name, not
/// a resolved owning part — see that function's doc-test call sites).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelationshipRow {
    pub id: String,
    pub type_uri: String,
    pub target: String,
    /// Raw `TargetMode` value ("External"/"Internal"), verbatim; `None`
    /// when the attribute is absent (OPC default = Internal).
    pub target_mode: Option<String>,
}

/// SEC-REQ-1 resource ceiling (SPEC-14 "Ceiling quick-reference
/// (consolidated)": row `content-types entries`, default 65,536,
/// error-detail key `max_ct_entries`). `[Content_Types].xml`'s own
/// `Default` + `Override` row count, combined — this module's own
/// independent scanner (module doc comment: "reusing none of
/// `xenon_model`'s types or `xenon-xml`'s event parser") never passes
/// through `xenon_xml::guard`'s SEC-REQ-2 ceilings, so a hostile part's row
/// flood is otherwise unbounded here specifically (SEC-REQ-1:
/// "untrusted-by-default... all parsing runs under resource ceilings";
/// abuse case A4 "relationship-graph... at scale" / A10 "resource-ceiling
/// probing"). Checked incrementally as rows are collected — ceilings
/// precede allocation proportional to untrusted values (Panic-freedom
/// argument (c)) — rather than after building the whole row set, and the
/// ceiling also bounds [`diff_defaults`]/[`diff_overrides`]'s own
/// worst-case $O(n^2)$ rename-pairing loop below by construction.
pub const MAX_CT_ENTRIES: usize = 65_536;

/// SEC-REQ-1 resource ceiling (SPEC-14 "Ceiling quick-reference
/// (consolidated)": row `rels per part`, default 65,536, error-detail key
/// `max_rels`). One `.rels` part's own `Relationship` row count — same
/// rationale as [`MAX_CT_ENTRIES`] (this module has no ceiling of its own
/// otherwise, and bounds [`diff_relationships`]'s $O(n^2)$ rename-pairing
/// loop).
pub const MAX_RELS_PER_PART: usize = 65_536;

/// Parse `[Content_Types].xml` bytes into its row set. `None` when the
/// bytes are not UTF-8, no `Types`-local-named root start tag is found at
/// all (this reader's own confidence gate — see module doc comment: a
/// `None` here tells the caller "fall back to a raw byte diff", not "this
/// package has zero content types"), or the combined `Default`+`Override`
/// row count exceeds [`MAX_CT_ENTRIES`] (SEC-REQ-1; same "fall back, never
/// unbounded work" contract — a ceiling breach degrades exactly like an
/// unparseable part, it does not panic and does not silently keep scanning
/// past the ceiling). A row missing a required attribute is skipped
/// (tolerant per-row walk, the same posture
/// `xenon_model::content_types::ContentTypeMap::from_tree`'s own doc
/// comment states — "rows missing a required attribute ... are skipped"),
/// not fatal to the whole parse.
pub fn parse_content_types(bytes: &[u8]) -> Option<ContentTypeRows> {
    let text = core::str::from_utf8(bytes).ok()?;
    let tags = start_tags(text);
    tags.iter().find(|(name, _)| *name == "Types")?;

    let mut rows = ContentTypeRows::default();
    for (name, attrs) in &tags {
        match *name {
            "Default" => {
                let attrs = parse_attrs(attrs);
                if let (Some(extension), Some(content_type)) = (
                    find_attr(&attrs, "Extension"),
                    find_attr(&attrs, "ContentType"),
                ) {
                    rows.defaults.push(DefaultRow {
                        extension,
                        content_type,
                    });
                    if rows.defaults.len() + rows.overrides.len() > MAX_CT_ENTRIES {
                        return None;
                    }
                }
            }
            "Override" => {
                let attrs = parse_attrs(attrs);
                if let (Some(part_name), Some(content_type)) = (
                    find_attr(&attrs, "PartName"),
                    find_attr(&attrs, "ContentType"),
                ) {
                    rows.overrides.push(OverrideRow {
                        part_name,
                        content_type,
                    });
                    if rows.defaults.len() + rows.overrides.len() > MAX_CT_ENTRIES {
                        return None;
                    }
                }
            }
            _ => {}
        }
    }
    Some(rows)
}

/// Parse a `*.rels` part's bytes into its `Relationship` row set. `None`
/// under the same conditions as [`parse_content_types`] (not UTF-8, no
/// `Relationships`-local-named root found, or the row count exceeds
/// [`MAX_RELS_PER_PART`], SEC-REQ-1).
pub fn parse_relationships(bytes: &[u8]) -> Option<Vec<RelationshipRow>> {
    let text = core::str::from_utf8(bytes).ok()?;
    let tags = start_tags(text);
    tags.iter().find(|(name, _)| *name == "Relationships")?;

    let mut rows = Vec::new();
    for (name, attrs) in &tags {
        if *name != "Relationship" {
            continue;
        }
        let attrs = parse_attrs(attrs);
        if let (Some(id), Some(type_uri), Some(target)) = (
            find_attr(&attrs, "Id"),
            find_attr(&attrs, "Type"),
            find_attr(&attrs, "Target"),
        ) {
            rows.push(RelationshipRow {
                id,
                type_uri,
                target,
                target_mode: find_attr(&attrs, "TargetMode"),
            });
            if rows.len() > MAX_RELS_PER_PART {
                return None;
            }
        }
    }
    Some(rows)
}

// ------------------------------------------------------------------------
// Row-set diff: added / removed / renamed, the "classified likewise" of
// IO-A4 step 5 — the exact same three-way shape `package_loss`'s own
// whole-part join already uses (dropped+added, then a same-value pairing
// heuristic recorded as an additional rename finding on top).
// ------------------------------------------------------------------------

/// One row present in one row set but not the other, after matching each
/// row in `a` against at most one equal row in `b` (multiset difference,
/// not a plain set difference — two identical rows in `a` and only one in
/// `b` leaves exactly one of `a`'s rows "removed", not neither or both).
/// Returns `(removed_from_a, added_in_b)`, each in its own original file
/// order among the rows that did not find a match.
fn multiset_diff<T: Clone + PartialEq>(a: &[T], b: &[T]) -> (Vec<T>, Vec<T>) {
    let mut unmatched_b: Vec<Option<&T>> = b.iter().map(Some).collect();
    let mut removed = Vec::new();
    for row in a {
        match unmatched_b
            .iter_mut()
            .find(|slot| slot.as_deref() == Some(row))
        {
            Some(slot) => *slot = None,
            None => removed.push(row.clone()),
        }
    }
    let added = unmatched_b.into_iter().flatten().cloned().collect();
    (removed, added)
}

/// `Default` row diff: added/removed by full-row multiset difference, plus
/// a rename pairing (same `content_type`, different `extension` — the
/// same "identical [non-key] content, different key" heuristic
/// `package_loss::detect_package_losses`'s own whole-part rename detection
/// uses, one level down).
pub struct DefaultRowDiff {
    pub removed: Vec<DefaultRow>,
    pub added: Vec<DefaultRow>,
    pub renamed: Vec<(DefaultRow, DefaultRow)>,
}

pub fn diff_defaults(input: &[DefaultRow], output: &[DefaultRow]) -> DefaultRowDiff {
    let (removed, added) = multiset_diff(input, output);
    let mut renamed = Vec::new();
    for r in &removed {
        for a in &added {
            if r.content_type == a.content_type {
                renamed.push((r.clone(), a.clone()));
            }
        }
    }
    DefaultRowDiff {
        removed,
        added,
        renamed,
    }
}

/// `Override` row diff — same shape as [`diff_defaults`], keyed on
/// `part_name` instead of `extension`.
pub struct OverrideRowDiff {
    pub removed: Vec<OverrideRow>,
    pub added: Vec<OverrideRow>,
    pub renamed: Vec<(OverrideRow, OverrideRow)>,
}

pub fn diff_overrides(input: &[OverrideRow], output: &[OverrideRow]) -> OverrideRowDiff {
    let (removed, added) = multiset_diff(input, output);
    let mut renamed = Vec::new();
    for r in &removed {
        for a in &added {
            if r.content_type == a.content_type {
                renamed.push((r.clone(), a.clone()));
            }
        }
    }
    OverrideRowDiff {
        removed,
        added,
        renamed,
    }
}

/// `Relationship` row diff, one `.rels` part at a time — same shape again,
/// keyed on `id`; the rename pairing matches on `(type_uri, target,
/// target_mode)` staying identical while `id` changes.
pub struct RelationshipRowDiff {
    pub removed: Vec<RelationshipRow>,
    pub added: Vec<RelationshipRow>,
    pub renamed: Vec<(RelationshipRow, RelationshipRow)>,
}

pub fn diff_relationships(
    input: &[RelationshipRow],
    output: &[RelationshipRow],
) -> RelationshipRowDiff {
    let (removed, added) = multiset_diff(input, output);
    let mut renamed = Vec::new();
    for r in &removed {
        for a in &added {
            if r.type_uri == a.type_uri && r.target == a.target && r.target_mode == a.target_mode {
                renamed.push((r.clone(), a.clone()));
            }
        }
    }
    RelationshipRowDiff {
        removed,
        added,
        renamed,
    }
}

// ------------------------------------------------------------------------
// The narrow attribute-only tag scanner. Not a general XML parser — see
// module doc comment for the exact, deliberately small shape it covers.
// ------------------------------------------------------------------------

/// Every start tag (open or self-closing) in `xml`, as `(local_name,
/// raw_attrs_text)`. Comments, CDATA sections, processing instructions,
/// DOCTYPE-shaped `<!...>` markup, and end tags are scanned over, not
/// returned. Quote-aware: a `>` inside a quoted attribute value never ends
/// the tag early (a `Target` URI is free to contain one, however unlikely
/// in practice).
fn start_tags(xml: &str) -> Vec<(&str, &str)> {
    let mut tags = Vec::new();
    let mut i = 0usize;
    while let Some(rel) = xml[i..].find('<') {
        let lt = i + rel;
        let rest = &xml[lt..];
        if rest.starts_with("<!--") {
            i = match rest.find("-->") {
                Some(end) => lt + end + 3,
                None => break,
            };
            continue;
        }
        if rest.starts_with("<![CDATA[") {
            i = match rest.find("]]>") {
                Some(end) => lt + end + 3,
                None => break,
            };
            continue;
        }
        if rest.starts_with("<?") {
            i = match rest.find("?>") {
                Some(end) => lt + end + 2,
                None => break,
            };
            continue;
        }
        if rest.starts_with("<!") || rest.starts_with("</") {
            i = match rest.find('>') {
                Some(end) => lt + end + 1,
                None => break,
            };
            continue;
        }
        let Some(tag_end) = find_tag_end(rest) else {
            break;
        };
        // `rest[1..tag_end]`: strip the leading '<', up to (not including)
        // the terminating '>'.
        let tag_str = &rest[1..tag_end];
        let self_closing = tag_str.ends_with('/');
        let tag_body = if self_closing {
            &tag_str[..tag_str.len() - 1]
        } else {
            tag_str
        };
        let name_end = tag_body
            .find(|c: char| c.is_whitespace())
            .unwrap_or(tag_body.len());
        let (name, attrs) = tag_body.split_at(name_end);
        if !name.is_empty() {
            tags.push((local_name(name), attrs));
        }
        i = lt + tag_end + 1;
    }
    tags
}

/// Byte offset (relative to `rest`, which starts with `<`) of the `>` that
/// closes this tag, skipping over any quoted attribute value. `None` if
/// the tag never closes before EOF (truncated/malformed input — the
/// scanner just stops rather than looping).
fn find_tag_end(rest: &str) -> Option<usize> {
    let bytes = rest.as_bytes();
    let mut i = 1; // past the leading '<'
    let mut quote: Option<u8> = None;
    while i < bytes.len() {
        let b = bytes[i];
        match quote {
            Some(q) if b == q => quote = None,
            Some(_) => {}
            None if b == b'"' || b == b'\'' => quote = Some(b),
            None if b == b'>' => return Some(i),
            None => {}
        }
        i += 1;
    }
    None
}

/// Element-local name: bytes after the last `:` (namespace prefix
/// stripped) — the same rule `xenon_model::content_types::local_name`
/// uses, independently reimplemented per this module's own doc comment.
fn local_name(name: &str) -> &str {
    match name.rfind(':') {
        Some(idx) => &name[idx + 1..],
        None => name,
    }
}

/// Parse one tag's raw attribute text into `(name, decoded_value)` pairs,
/// in document order. Tolerant: anything that does not parse as a clean
/// `name="value"`/`name='value'` pair is skipped, one token at a time —
/// every branch below advances the cursor by at least one byte before its
/// next iteration (either by consuming a token or by an explicit `i += 1`
/// fallback), so malformed attribute text can only shrink the returned
/// list, never hang the scan (IO-REQ-15 posture, held at this narrower
/// grain too).
fn parse_attrs(attrs: &str) -> Vec<(&str, String)> {
    let bytes = attrs.as_bytes();
    let mut out = Vec::new();
    let mut i = 0usize;
    loop {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let name_start = i;
        while i < bytes.len()
            && bytes[i] != b'='
            && bytes[i] != b'/'
            && !bytes[i].is_ascii_whitespace()
        {
            i += 1;
        }
        if i == name_start {
            // Stuck on a character that cannot start a name (stray '/' or
            // similar malformed leftover) — skip it and resync.
            i += 1;
            continue;
        }
        let name = &attrs[name_start..i];
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] != b'=' {
            // No '=' follows this name: not a valid attribute. Advance
            // past whatever character stopped the name scan so the next
            // iteration makes progress (`i` may equal `bytes.len()`
            // already, which the top-of-loop check catches).
            if i < bytes.len() {
                i += 1;
            }
            continue;
        }
        i += 1; // past '='
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let Some(&quote) = bytes.get(i) else {
            break;
        };
        if quote != b'"' && quote != b'\'' {
            // Unquoted value: not valid XML attribute syntax. Skip this
            // one character and resync rather than guessing a value.
            i += 1;
            continue;
        }
        i += 1; // past the opening quote
        let val_start = i;
        while i < bytes.len() && bytes[i] != quote {
            i += 1;
        }
        let raw_value = &attrs[val_start..i];
        if i < bytes.len() {
            i += 1; // past the closing quote
        }
        out.push((name, decode_entities(raw_value)));
    }
    out
}

fn find_attr(attrs: &[(&str, String)], key: &str) -> Option<String> {
    attrs
        .iter()
        .find(|(k, _)| *k == key)
        .map(|(_, v)| v.clone())
}

/// Decode the five predefined XML entities plus numeric character
/// references (`&#NN;` / `&#xHH;`) in an attribute value. An `&` that does
/// not begin a recognized entity (no terminating `;` found, or the name
/// between `&`/`;` is not one of the known forms) is passed through
/// verbatim rather than treated as an error — tolerant, matching this
/// module's whole-file posture.
fn decode_entities(raw: &str) -> String {
    if !raw.contains('&') {
        return raw.to_string();
    }
    let mut out = String::with_capacity(raw.len());
    let bytes = raw.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] != b'&' {
            // `i` is always a char boundary here (every branch below only
            // ever advances it by a whole char's `len_utf8()` or past a
            // single-byte ASCII `&`/`;`) — but this workspace's own
            // `clippy::expect_used = "deny"` policy (root `Cargo.toml`'s
            // `[workspace.lints.clippy]`) still applies to this
            // non-test module, so the theoretical `None` case degrades to
            // the Unicode replacement character rather than calling
            // `.expect()`, matching this module's own "never panics"
            // posture (module doc comment) at the letter, not just in
            // practice.
            let ch = raw[i..].chars().next().unwrap_or('\u{FFFD}');
            out.push(ch);
            i += ch.len_utf8();
            continue;
        }
        let Some(semi_rel) = raw[i..].find(';') else {
            out.push('&');
            i += 1;
            continue;
        };
        let entity = &raw[i + 1..i + semi_rel];
        let decoded = match entity {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ if entity.starts_with("#x") || entity.starts_with("#X") => {
                u32::from_str_radix(&entity[2..], 16)
                    .ok()
                    .and_then(char::from_u32)
            }
            _ if entity.starts_with('#') => {
                entity[1..].parse::<u32>().ok().and_then(char::from_u32)
            }
            _ => None,
        };
        match decoded {
            Some(c) => {
                out.push(c);
                i += semi_rel + 1;
            }
            None => {
                out.push('&');
                i += 1;
            }
        }
    }
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    const REAL_CONTENT_TYPES: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/ppt/presentation.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml"/>
  <Override PartName="/ppt/slides/slide1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/>
</Types>"#;

    const REAL_RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster" Target="slideMasters/slideMaster1.xml"/>
  <Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide1.xml"/>
</Relationships>"#;

    #[test]
    fn parses_a_real_content_types_file() {
        let rows = parse_content_types(REAL_CONTENT_TYPES).expect("parse");
        assert_eq!(rows.defaults.len(), 2);
        assert_eq!(rows.overrides.len(), 2);
        assert_eq!(rows.defaults[0].extension, "rels");
        assert_eq!(
            rows.defaults[0].content_type,
            "application/vnd.openxmlformats-package.relationships+xml"
        );
        assert_eq!(rows.overrides[1].part_name, "/ppt/slides/slide1.xml");
        assert_eq!(
            rows.overrides[1].content_type,
            "application/vnd.openxmlformats-officedocument.presentationml.slide+xml"
        );
    }

    #[test]
    fn parses_a_real_rels_file() {
        let rows = parse_relationships(REAL_RELS).expect("parse");
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].id, "rId1");
        assert_eq!(
            rows[0].type_uri,
            "http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster"
        );
        assert_eq!(rows[0].target, "slideMasters/slideMaster1.xml");
        assert_eq!(rows[0].target_mode, None);
        assert_eq!(rows[1].id, "rId2");
    }

    #[test]
    fn target_mode_external_is_captured_verbatim() {
        let xml = br#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId9" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink" Target="https://example.com/" TargetMode="External"/>
</Relationships>"#;
        let rows = parse_relationships(xml).expect("parse");
        assert_eq!(rows[0].target_mode.as_deref(), Some("External"));
    }

    #[test]
    fn single_quoted_attributes_parse_too() {
        let xml = br#"<Types xmlns='http://schemas.openxmlformats.org/package/2006/content-types'><Default Extension='png' ContentType='image/png'/></Types>"#;
        let rows = parse_content_types(xml).expect("parse");
        assert_eq!(rows.defaults[0].extension, "png");
        assert_eq!(rows.defaults[0].content_type, "image/png");
    }

    #[test]
    fn entities_are_decoded_in_attribute_values() {
        let xml = br#"<Relationships><Relationship Id="rId1" Type="t" Target="a&amp;b&lt;c&gt;&quot;d&apos;&#65;&#x42;"/></Relationships>"#;
        let rows = parse_relationships(xml).expect("parse");
        assert_eq!(rows[0].target, "a&b<c>\"d'AB");
    }

    #[test]
    fn row_missing_required_attribute_is_skipped_not_fatal() {
        let xml = br#"<Types><Default Extension="xml"/><Default Extension="png" ContentType="image/png"/></Types>"#;
        let rows = parse_content_types(xml).expect("parse");
        // The first row (missing ContentType) is dropped; the second
        // survives — one malformed row does not abort the whole parse.
        assert_eq!(rows.defaults.len(), 1);
        assert_eq!(rows.defaults[0].extension, "png");
    }

    #[test]
    fn non_utf8_bytes_return_none() {
        assert!(parse_content_types(&[0xFF, 0xFE, 0x00, 0x01]).is_none());
        assert!(parse_relationships(&[0xFF, 0xFE, 0x00, 0x01]).is_none());
    }

    #[test]
    fn missing_root_element_returns_none() {
        assert!(parse_content_types(b"<NotTypes/>").is_none());
        assert!(parse_relationships(b"<NotRelationships/>").is_none());
    }

    #[test]
    fn scanner_never_hangs_on_malformed_tag_soup() {
        // A grab-bag of unterminated/garbage attribute shapes; the only
        // assertion that matters is that this returns at all (a hang here
        // would time out the test binary, not silently pass).
        let samples: &[&[u8]] = &[
            b"<Types",
            b"<Types a",
            b"<Types a=",
            b"<Types a=\"unterminated",
            b"<Types a=b c=\"ok\"/>",
            b"<Types /// a=\"1\"/>",
            b"<Types <Override PartName=\"/x\" ContentType=\"y\"/>",
        ];
        for sample in samples {
            let _ = parse_content_types(sample);
        }
    }

    #[test]
    fn override_diff_finds_added_removed_and_renamed() {
        let input = vec![
            OverrideRow {
                part_name: "/ppt/slides/slide1.xml".into(),
                content_type:
                    "application/vnd.openxmlformats-officedocument.presentationml.slide+xml".into(),
            },
            OverrideRow {
                part_name: "/ppt/theme/theme1.xml".into(),
                content_type: "application/vnd.openxmlformats-officedocument.theme+xml".into(),
            },
        ];
        let output = vec![
            OverrideRow {
                // Renamed: same content_type, different part_name.
                part_name: "/ppt/slides/slide9.xml".into(),
                content_type:
                    "application/vnd.openxmlformats-officedocument.presentationml.slide+xml".into(),
            },
            OverrideRow {
                part_name: "/ppt/theme/theme1.xml".into(),
                content_type: "application/vnd.openxmlformats-officedocument.theme+xml".into(),
            },
            OverrideRow {
                // Added: brand-new row.
                part_name: "/ppt/notesMasters/notesMaster1.xml".into(),
                content_type:
                    "application/vnd.openxmlformats-officedocument.presentationml.notesMaster+xml"
                        .into(),
            },
        ];
        let diff = diff_overrides(&input, &output);
        assert_eq!(diff.removed.len(), 1);
        assert_eq!(diff.removed[0].part_name, "/ppt/slides/slide1.xml");
        assert_eq!(diff.added.len(), 2);
        assert!(diff
            .added
            .iter()
            .any(|a| a.part_name == "/ppt/slides/slide9.xml"));
        assert!(diff
            .added
            .iter()
            .any(|a| a.part_name == "/ppt/notesMasters/notesMaster1.xml"));
        assert_eq!(diff.renamed.len(), 1);
        assert_eq!(diff.renamed[0].0.part_name, "/ppt/slides/slide1.xml");
        assert_eq!(diff.renamed[0].1.part_name, "/ppt/slides/slide9.xml");
    }

    #[test]
    fn relationship_diff_finds_an_added_edge() {
        let input = vec![RelationshipRow {
            id: "rId1".into(),
            type_uri:
                "http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster"
                    .into(),
            target: "slideMasters/slideMaster1.xml".into(),
            target_mode: None,
        }];
        let output = vec![
            input[0].clone(),
            RelationshipRow {
                id: "rId2".into(),
                type_uri:
                    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide"
                        .into(),
                target: "slides/slide1.xml".into(),
                target_mode: None,
            },
        ];
        let diff = diff_relationships(&input, &output);
        assert!(diff.removed.is_empty());
        assert_eq!(diff.added.len(), 1);
        assert_eq!(diff.added[0].id, "rId2");
        assert!(diff.renamed.is_empty());
    }

    #[test]
    fn relationship_diff_finds_a_renamed_id() {
        let input = vec![RelationshipRow {
            id: "rId1".into(),
            type_uri: "http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide"
                .into(),
            target: "slides/slide1.xml".into(),
            target_mode: None,
        }];
        let output = vec![RelationshipRow {
            id: "rId7".into(),
            type_uri: "http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide"
                .into(),
            target: "slides/slide1.xml".into(),
            target_mode: None,
        }];
        let diff = diff_relationships(&input, &output);
        assert_eq!(diff.removed.len(), 1);
        assert_eq!(diff.added.len(), 1);
        assert_eq!(diff.renamed.len(), 1);
        assert_eq!(diff.renamed[0].0.id, "rId1");
        assert_eq!(diff.renamed[0].1.id, "rId7");
    }

    #[test]
    fn duplicate_rows_use_multiset_not_set_semantics() {
        // Two identical rows on the input side, only one on the output
        // side: exactly one must be reported removed, not zero (a plain
        // `HashSet`-style set-difference would report zero here since the
        // value is still "present").
        let dup = OverrideRow {
            part_name: "/ppt/slides/slide1.xml".into(),
            content_type: "application/vnd.openxmlformats-officedocument.presentationml.slide+xml"
                .into(),
        };
        let input = vec![dup.clone(), dup.clone()];
        let output = vec![dup];
        let diff = diff_overrides(&input, &output);
        assert_eq!(diff.removed.len(), 1);
        assert!(diff.added.is_empty());
    }

    #[test]
    fn identical_row_sets_produce_no_diff() {
        let rows = parse_content_types(REAL_CONTENT_TYPES).expect("parse");
        let diff = diff_overrides(&rows.overrides, &rows.overrides);
        assert!(diff.removed.is_empty());
        assert!(diff.added.is_empty());
        assert!(diff.renamed.is_empty());
        let ddiff = diff_defaults(&rows.defaults, &rows.defaults);
        assert!(ddiff.removed.is_empty());
        assert!(ddiff.added.is_empty());
        assert!(ddiff.renamed.is_empty());
    }

    // ------------------------------------------------------------------
    // SEC-REQ-1 resource ceilings (SPEC-14 "Ceiling quick-reference":
    // `max_ct_entries` / `max_rels`, both 65,536 default) -- this module's
    // own module doc comment states the rationale: this scanner never runs
    // behind `xenon_xml::guard`'s SEC-REQ-2 gate, so it must bound itself.
    // ------------------------------------------------------------------

    /// `n` distinct, minimal `<Default .../>` rows, each its own extension
    /// (a duplicate `Extension` would still count as its own row here --
    /// this module dedupes nothing -- but distinct values keep the fixture
    /// honest about "n real rows", not "1 row repeated").
    fn content_types_xml_with_n_defaults(n: usize) -> Vec<u8> {
        let mut xml = String::from(
            r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">"#,
        );
        for i in 0..n {
            xml.push_str(&format!(
                r#"<Default Extension="e{i}" ContentType="application/x-{i}"/>"#
            ));
        }
        xml.push_str("</Types>");
        xml.into_bytes()
    }

    fn rels_xml_with_n_relationships(n: usize) -> Vec<u8> {
        let mut xml = String::from(
            r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">"#,
        );
        for i in 0..n {
            xml.push_str(&format!(
                r#"<Relationship Id="rId{i}" Type="t" Target="part{i}.xml"/>"#
            ));
        }
        xml.push_str("</Relationships>");
        xml.into_bytes()
    }

    #[test]
    fn content_types_at_the_max_ct_entries_ceiling_still_parses() {
        let xml = content_types_xml_with_n_defaults(MAX_CT_ENTRIES);
        let rows = parse_content_types(&xml).expect("exactly at the ceiling must still parse");
        assert_eq!(rows.defaults.len(), MAX_CT_ENTRIES);
    }

    #[test]
    fn content_types_past_the_max_ct_entries_ceiling_falls_back_to_none() {
        let xml = content_types_xml_with_n_defaults(MAX_CT_ENTRIES + 1);
        assert!(
            parse_content_types(&xml).is_none(),
            "SEC-REQ-1: one row past max_ct_entries must degrade to the same \
             \"fall back to raw byte diff\" None every other unparseable-part \
             case uses, not attempt the unbounded row-by-row scan"
        );
    }

    #[test]
    fn content_types_ceiling_counts_defaults_and_overrides_combined() {
        // The ceiling is one combined budget (module doc comment: "the
        // combined Default+Override row count"), not two separate budgets
        // that would let a hostile part carry 65,536 of *each* kind.
        let mut xml = String::from(
            r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">"#,
        );
        for i in 0..MAX_CT_ENTRIES {
            xml.push_str(&format!(
                r#"<Default Extension="e{i}" ContentType="application/x-{i}"/>"#
            ));
        }
        xml.push_str(r#"<Override PartName="/one/more.xml" ContentType="application/x-over"/>"#);
        xml.push_str("</Types>");
        assert!(
            parse_content_types(xml.as_bytes()).is_none(),
            "65,536 Default rows + 1 Override row must breach the combined ceiling"
        );
    }

    #[test]
    fn relationships_at_the_max_rels_ceiling_still_parses() {
        let xml = rels_xml_with_n_relationships(MAX_RELS_PER_PART);
        let rows = parse_relationships(&xml).expect("exactly at the ceiling must still parse");
        assert_eq!(rows.len(), MAX_RELS_PER_PART);
    }

    #[test]
    fn relationships_past_the_max_rels_ceiling_falls_back_to_none() {
        let xml = rels_xml_with_n_relationships(MAX_RELS_PER_PART + 1);
        assert!(
            parse_relationships(&xml).is_none(),
            "SEC-REQ-1: one relationship past max_rels must degrade to None \
             rather than attempt the unbounded row-by-row scan"
        );
    }
}
