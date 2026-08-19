//! `xenon inspect <file>` composition (SPEC-11 v1.9 expansion, "Per-command
//! reference (expanded)": `xenon inspect FILE [--query JSON | --kind K ...]
//! [--paginate]`: "thin `model_view` passthrough; `--paginate` streams
//! NDJSON pages ... for large decks").
//!
//! **Second real subcommand, same posture as [`crate::open`]**: lives in
//! `xenon-core`, not `xenon-cli`, for the identical ARCH-REQ-1 reason that
//! module's own doc comment already states (`xenon-cli`'s `Cargo.toml`
//! only allows a dependency edge to `xenon-core`, so the CLI crate cannot
//! reach `xenon-model`/`xenon-opc`/`xenon-xml` directly to call
//! `Package::open` itself) -- `xenon-cli`'s own `run_inspect` does nothing
//! but call [`inspect_view`], map the result/error to an exit code, and
//! format it (CLI-INV-1).
//!
//! **"the existing typed model" this composes**, per this run's own
//! assignment: [`crate::presentation`]'s `typed_slide_order`/
//! `typed_master_order`/`typed_notes_master` -- the [`crate::presentation::
//! Slide`]/[`crate::presentation::SlideMaster`]/[`crate::presentation::
//! NotesMaster`] object-graph entities a prior round already built (id +
//! part name, `Slide` also carrying its own resolved `layout_ref`). This
//! module adds no new typed field to that graph (per the standing
//! "read `tree.rs`/`object_id.rs` before adding a new typed field" rule --
//! nothing here is a new typed field, only a read-only composition over
//! what already exists); it is a pure read/reshape over the existing
//! object graph, exactly [`crate::open::open_summary`]'s own posture one
//! command over.
//!
//! **A registry-discipline note, same posture as flags (a)-(m) in
//! `docs/PROGRESS.md`**: SPEC-11 names this same read-only "give me the
//! model" surface twice, under two different command names, in two
//! different sections that never cross-reference each other -- the
//! "Command reference (normative)" table's own `xenon read <file>
//! [--query <op>] [--slide <n>] [--object <id>] [--offset/--limit] ->
//! ModelView JSON; exit 0/2` row, and the later "v1.9 EXPANSION"'s own
//! `xenon inspect FILE [--query JSON | --kind K ...] [--paginate]`
//! subsection. Neither section says `read` was renamed to `inspect`, nor
//! that both commands coexist; the "Self-contained machine-output
//! contract" section's own single-document-commands list names `inspect`,
//! not `read`, suggesting `inspect` is the later, intended name -- which is
//! the reading this module and `xenon-cli`'s own `run_inspect` follow (the
//! command is `xenon inspect`, not `xenon read`), consistent with this
//! run's own assignment. A registry-disciplined spec edit should reconcile
//! the two names; until then, code follows the v1.9 name, same precedent
//! flag (k) already set for this same spec file's exit-code-matrix
//! contradiction.
//!
//! **Deliberately narrow, like every other command in this codebase's own
//! established pattern**: no `--query`/`--kind`/`--paginate`/`--object`/
//! `--offset`/`--limit` selection surface exists yet -- this always
//! returns the *entire* resolved slide/master/notes-master list, the
//! read-only object-graph facts `crate::presentation` already exposes,
//! nothing more (no shapes, no per-object text/geometry -- that graph
//! itself does not model those yet, per `crate::presentation`'s own
//! top-of-file scope note). No NDJSON streaming (`--paginate`) either.
//! `xenon-cli`'s own `run_inspect` therefore always emits a single JSON
//! document under `--json`, never NDJSON pages, same CLI-REQ-8 "one
//! document, nothing else" discipline `open --json` already follows.

use xenon_model::object_id::ObjectId;
use xenon_model::package::{Package, PackageError};
use xenon_opc::container::OpcLimits;
use xenon_xml::guard::XmlLimits;

/// One resolved slide entry of `xenon inspect`'s own model view --
/// [`crate::presentation::Slide`] reshaped for a `xenon-cli` caller that
/// cannot name that type directly (no `xenon-model`/`xenon-core`-internal
/// dependency edge, ARCH-REQ-1) -- the same "wrap, don't leak a
/// lower-crate type name across the edge" posture [`crate::open::
/// PackageVariant`]'s own doc comment already states.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InspectSlide {
    pub id: ObjectId,
    pub part_name: String,
    /// The slide's own resolved slide-layout part name, or `None` when
    /// [`crate::presentation::Slide::layout_ref`] itself is `None` (no
    /// `p:sldLayout` relationship, a dangling/self-loop/external edge, or
    /// -- the fallback-list case below -- not even attempted). This
    /// reports the layout's *part name* only, not its own `ObjectId`
    /// -- `xenon inspect`'s SPEC-11 citation is a thin passthrough, not a
    /// full nested object graph; a caller that needs the layout's own id
    /// can derive it identically via `ObjectId::derive_part(name)`, the
    /// same derivation `crate::presentation::SlideLayout::id` itself uses.
    pub layout_part_name: Option<String>,
}

/// One resolved slide-master entry -- [`crate::presentation::SlideMaster`]
/// reshaped the same way [`InspectSlide`] reshapes `Slide`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InspectMaster {
    pub id: ObjectId,
    pub part_name: String,
}

/// The presentation's own single optional notes-master entry --
/// [`crate::presentation::NotesMaster`] reshaped the same way.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InspectNotesMaster {
    pub id: ObjectId,
    pub part_name: String,
}

/// `xenon inspect`'s entire model view: every resolved slide (in
/// `p:sldIdLst` document order, SPEC-01 INV-6), every resolved master (in
/// `p:sldMasterIdLst` document order), and the single optional notes
/// master.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InspectView {
    pub slides: Vec<InspectSlide>,
    pub masters: Vec<InspectMaster>,
    pub notes_master: Option<InspectNotesMaster>,
}

/// [`Package::open`] failure, surfaced typed for `xenon-cli`'s own
/// exit-code mapping -- identical shape and rationale to [`crate::open::
/// CliOpenError`] (wraps [`PackageError`] rather than re-deriving its own
/// catalog, since `PackageError`'s own `Display` already emits the `E_*`
/// name CLI-REQ-2 requires on stderr).
#[derive(Debug)]
pub struct CliInspectError(PackageError);

impl core::fmt::Display for CliInspectError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl std::error::Error for CliInspectError {}

impl CliInspectError {
    /// The API-REQ-27 `error-0.1` JSON record for this failure -- identical
    /// rationale to [`crate::open::CliOpenError::record`] (this type's own
    /// doc comment already states this is the same shape/reason
    /// `CliOpenError` wraps `PackageError`). Stage `"inspect"`, not
    /// `"open"`: the same stage-naming convention
    /// [`crate::verify::verify_document`]'s own `map_package_error("verify",
    /// ...)` call already establishes for a `Package::open` failure reached
    /// from a non-`open` command -- the stage names the command the caller
    /// actually ran, not the internal call that happened to fail.
    #[must_use]
    pub fn record(&self) -> String {
        crate::error::map_package_error("inspect", &self.0)
            .record()
            .to_string()
    }
}

/// Open `pptx_bytes` and compute [`InspectView`] -- the entire `xenon
/// inspect` composition; `xenon-cli`'s own `run_inspect` does nothing but
/// call this, map `Ok`/`Err` to an exit code, and format the result
/// (CLI-INV-1), the identical division of labor [`crate::open::
/// open_summary`] already established for `open`.
pub fn inspect_view(pptx_bytes: &[u8]) -> Result<InspectView, CliInspectError> {
    let xml_limits = XmlLimits::default();
    let package =
        Package::open(pptx_bytes, &OpcLimits::default(), &xml_limits).map_err(CliInspectError)?;

    Ok(InspectView {
        slides: slides_view(&package, &xml_limits),
        masters: masters_view(&package, &xml_limits),
        notes_master: notes_master_view(&package, &xml_limits),
    })
}

/// [`crate::presentation::typed_slide_order`]'s resolved list, reshaped to
/// [`InspectSlide`], falling back to [`crate::render::slide_part_names`]'s
/// lexicographic list when `p:sldIdLst` is structurally absent -- the
/// identical two-call fallback recipe [`crate::open::open_summary`]'s own
/// `slides_len` helper already uses for its slide *count* (see that
/// function's own doc comment), extended here to full entries rather than
/// just a length.
///
/// **One honest, documented narrowing versus the typed-order path**: the
/// fallback path cannot resolve `layout_part_name` (`typed_layout_ref_for_slide`
/// is private to `crate::presentation`, and re-deriving its own rel-graph
/// walk here would be a second, divergent copy of that exact logic rather
/// than reuse) -- every fallback-path [`InspectSlide`] therefore reports
/// `layout_part_name: None` unconditionally, whether or not the slide
/// actually has a resolvable layout. This path is not exercised by any
/// `corpus/00_smoke` fixture today (all four already have a structurally
/// present `p:sldIdLst`, confirmed by `crate::presentation`'s own
/// `slide_order` tests), so this is a documented gap for a real-but-rare
/// input shape, not a silently wrong answer on any file this run could
/// test against.
fn slides_view(package: &Package, limits: &XmlLimits) -> Vec<InspectSlide> {
    if let Some(slides) = crate::presentation::typed_slide_order(package, limits) {
        slides
            .into_iter()
            .map(|s| InspectSlide {
                id: s.id,
                layout_part_name: s.layout_ref.map(|l| l.part_name),
                part_name: s.part_name,
            })
            .collect()
    } else {
        crate::render::slide_part_names(package)
            .into_iter()
            .map(|part_name| InspectSlide {
                id: ObjectId::derive_part(&part_name),
                layout_part_name: None,
                part_name,
            })
            .collect()
    }
}

/// [`crate::presentation::typed_master_order`]'s resolved list, reshaped to
/// [`InspectMaster`]. `p:sldMasterIdLst` absent -> empty list (no
/// lexicographic-fallback precedent exists for masters anywhere else in
/// this codebase, so none is invented here -- an honest empty list, not a
/// guess).
fn masters_view(package: &Package, limits: &XmlLimits) -> Vec<InspectMaster> {
    crate::presentation::typed_master_order(package, limits)
        .unwrap_or_default()
        .into_iter()
        .map(|m| InspectMaster {
            id: m.id,
            part_name: m.part_name,
        })
        .collect()
}

/// [`crate::presentation::typed_notes_master`]'s resolved entry, reshaped
/// to [`InspectNotesMaster`].
fn notes_master_view(package: &Package, limits: &XmlLimits) -> Option<InspectNotesMaster> {
    crate::presentation::typed_notes_master(package, limits).map(|n| InspectNotesMaster {
        id: n.id,
        part_name: n.part_name,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use std::fs;

    fn corpus_path(name: &str) -> std::path::PathBuf {
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("corpus")
            .join("00_smoke")
            .join(name)
    }

    #[test]
    fn inspect_view_resolves_three_slides_in_document_order_with_layouts_on_three_slides_fixture() {
        // ORDER/STRUCTURE, not just presence: pin the exact slide sequence
        // and each slide's own resolved layout, not just a count.
        let bytes = fs::read(corpus_path("three-slides.pptx")).expect("read fixture");
        let view = inspect_view(&bytes).expect("three-slides.pptx opens");
        assert_eq!(view.slides.len(), 3);
        assert!(view.slides[0].part_name.ends_with("slide1.xml"));
        assert!(view.slides[1].part_name.ends_with("slide2.xml"));
        assert!(view.slides[2].part_name.ends_with("slide3.xml"));
        for slide in &view.slides {
            let layout = slide
                .layout_part_name
                .as_deref()
                .unwrap_or_else(|| panic!("{}: layout_part_name must resolve", slide.part_name));
            assert!(layout.ends_with("slideLayout1.xml"));
            assert_eq!(
                slide.id,
                ObjectId::derive_part(&slide.part_name),
                "InspectSlide.id must be exactly ObjectId::derive_part(part_name)"
            );
        }
        // Masters: this fixture has exactly one slideMaster.
        assert_eq!(view.masters.len(), 1);
        assert!(view.masters[0].part_name.ends_with("slideMaster1.xml"));
        // No notesMasterIdLst in this fixture.
        assert_eq!(view.notes_master, None);
    }

    #[test]
    fn inspect_view_resolves_a_single_slide_on_minimal_fixture() {
        // A second, independent real fixture -- catches any coincidence
        // specific to the three-slide fixture's own numbering, same
        // discipline `crate::presentation`'s own test suite already
        // follows.
        let bytes = fs::read(corpus_path("minimal.pptx")).expect("read fixture");
        let view = inspect_view(&bytes).expect("minimal.pptx opens");
        assert_eq!(view.slides.len(), 1);
        assert!(view.slides[0].part_name.ends_with("slide1.xml"));
        assert!(
            view.slides[0]
                .layout_part_name
                .as_deref()
                .expect("minimal.pptx's one slide must resolve a layout_part_name")
                .ends_with("slideLayout1.xml"),
            "layout_part_name = {:?}",
            view.slides[0].layout_part_name
        );
        assert_eq!(view.masters.len(), 1);
    }

    #[test]
    fn inspect_view_slide_ids_are_pairwise_distinct_not_all_aliased_to_the_first() {
        // Same "don't just check presence" discipline
        // `typed_slide_order_resolves_same_part_names_as_slide_order_with_correct_ids`
        // already applies in `crate::presentation` -- a `.map()` bug that
        // aliases every id to the first slide's own would still pass a
        // test that only checks `slides.len()`.
        let bytes = fs::read(corpus_path("three-slides.pptx")).expect("read fixture");
        let view = inspect_view(&bytes).expect("three-slides.pptx opens");
        let ids: Vec<ObjectId> = view.slides.iter().map(|s| s.id).collect();
        for i in 0..ids.len() {
            for j in (i + 1)..ids.len() {
                assert_ne!(ids[i], ids[j], "slides {i} and {j} must have distinct ids");
            }
        }
    }

    #[test]
    fn inspect_view_returns_a_package_error_for_bytes_that_are_not_a_zip_at_all() {
        let bytes = b"not a zip file at all".to_vec();
        let err = inspect_view(&bytes).expect_err("garbage bytes must not open");
        let msg = err.to_string();
        assert!(
            msg.starts_with("E_NOT_OPC") || msg.contains("E_NOT_OPC"),
            "CLI-REQ-2: exit-2 failures must name an E_* code on stderr, got: {msg}"
        );
    }

    // ---------------------------- a part name carrying a literal `"` byte

    /// Stored-only ZIP builder -- same shape as `crate::presentation`'s own
    /// `tests::build_zip` (duplicated rather than shared: a private
    /// per-module test helper, not a library type, matching this
    /// codebase's established "small duplicated test helper" precedent --
    /// see that function's own doc comment).
    fn build_zip(members: &[(&str, &[u8])]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut cd = Vec::new();
        for (name, data) in members {
            let lho = u32::try_from(out.len()).expect("small archive");
            let size = u32::try_from(data.len()).expect("small member");
            out.extend_from_slice(b"PK\x03\x04");
            out.extend_from_slice(&20u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0x0021u16.to_le_bytes());
            out.extend_from_slice(&0u32.to_le_bytes());
            out.extend_from_slice(&size.to_le_bytes());
            out.extend_from_slice(&size.to_le_bytes());
            out.extend_from_slice(&(name.len() as u16).to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(name.as_bytes());
            out.extend_from_slice(data);
            cd.extend_from_slice(b"PK\x01\x02");
            cd.extend_from_slice(&20u16.to_le_bytes());
            cd.extend_from_slice(&20u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0x0021u16.to_le_bytes());
            cd.extend_from_slice(&0u32.to_le_bytes());
            cd.extend_from_slice(&size.to_le_bytes());
            cd.extend_from_slice(&size.to_le_bytes());
            cd.extend_from_slice(&(name.len() as u16).to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u32.to_le_bytes());
            cd.extend_from_slice(&lho.to_le_bytes());
            cd.extend_from_slice(name.as_bytes());
        }
        let cd_offset = u32::try_from(out.len()).expect("small archive");
        let cd_size = u32::try_from(cd.len()).expect("small archive");
        out.extend_from_slice(&cd);
        out.extend_from_slice(b"PK\x05\x06");
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&(members.len() as u16).to_le_bytes());
        out.extend_from_slice(&(members.len() as u16).to_le_bytes());
        out.extend_from_slice(&cd_size.to_le_bytes());
        out.extend_from_slice(&cd_offset.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }

    const CT_XML_QUOTE: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/ppt/presentation.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml"/>
</Types>"#;

    const PKG_RELS_QUOTE: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="ppt/presentation.xml"/>
</Relationships>"#;

    const PRESENTATION_XML_QUOTE: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:presentation xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:sldIdLst>
    <p:sldId id="256" r:id="rId2"/>
  </p:sldIdLst>
  <p:sldSz cx="12192000" cy="6858000"/>
</p:presentation>"#;

    /// `Target` uses a single-quote-delimited XML attribute specifically
    /// so its value can carry a literal, un-escaped `"` byte and still be
    /// well-formed XML (a double-quote-delimited attribute could not
    /// contain a raw `"` at all without its own `&quot;` escape, which
    /// would then decode to a *different* -- escaped-then-unescaped --
    /// part name than the raw-byte case this test means to exercise).
    const PRESENTATION_RELS_QUOTE: &[u8] = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target='slides/slide"1.xml'/>
</Relationships>"#;

    const BARE_SLIDE_XML_QUOTE: &[u8] =
        br#"<p:sld xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main"/>"#;

    /// **Real bug class, not a contrived one**: `xenon_opc::container::
    /// MemberEntry::part_name`'s own five `QuarantineReason` cases
    /// (backslash, `.`/`..` segments, a leading `/`, an empty segment, or
    /// non-UTF-8 bytes) are the *only* ways a ZIP member name is barred
    /// from becoming a part name -- a literal `"` byte is none of those,
    /// so a real, if pathological, `.pptx` can legally author a part name
    /// containing one, and `inspect_view` must resolve it byte-for-byte,
    /// not truncate or mangle it. Escaping that byte for `--json` output
    /// is `xenon-cli`'s own output-formatting concern (`json_escape_string`
    /// in `crates/xenon-cli/src/main.rs`), proven by a companion
    /// `xenon-cli::tests::inspect_cli` integration test -- this test only
    /// proves the *composition* carries the raw byte through unmolested.
    #[test]
    fn inspect_view_resolves_a_part_name_containing_a_literal_double_quote_byte() {
        let zip = build_zip(&[
            ("[Content_Types].xml", CT_XML_QUOTE),
            ("_rels/.rels", PKG_RELS_QUOTE),
            ("ppt/presentation.xml", PRESENTATION_XML_QUOTE),
            ("ppt/_rels/presentation.xml.rels", PRESENTATION_RELS_QUOTE),
            ("ppt/slides/slide\"1.xml", BARE_SLIDE_XML_QUOTE),
        ]);
        let view = inspect_view(&zip).expect("synthetic package opens");
        assert_eq!(view.slides.len(), 1);
        assert!(
            view.slides[0].part_name.contains('"'),
            "part_name must carry the real, unescaped quote byte verbatim: {:?}",
            view.slides[0].part_name
        );
        assert!(
            view.slides[0].part_name.ends_with("slide\"1.xml"),
            "part_name = {:?}",
            view.slides[0].part_name
        );
    }
}
