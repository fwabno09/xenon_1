//! xenon-opc: SPEC-03 File I/O and Preservation.
//!
//! W2 slice: the container-level read path of IO-A5 — encrypted-envelope
//! detection (IO-A3), comment-tolerant EOCD scan, central-directory walk,
//! traversal quarantine, the part inventory in central-directory order
//! (IO-REQ-9 / IO-INV-5), the IO-A2 pre-inflate declared-sum gate, and
//! per-member byte access with local-header consultation (stored members;
//! deflate members inflate under IO-A6 ceilings once the sanctioned inflate
//! dependency lands — see docs/dependency-intake.md).
//!
//! Round-trip skeleton: `writer` assembles a container from decided member
//! bytes under SPEC-03's pinned writer table (IO-A7); today it only proves
//! the "nothing is dirty" path (`reserialize_unedited`) — the model-level
//! clean/dirty writer lands separately.
//!
//! `fingerprint` computes the IO-REQ-23 input SHA-256 fingerprint (the
//! `input_sha256` report-envelope field, Appendix E) over the raw byte
//! stream, ahead of any ZIP/OPC interpretation — `xenon_model::Package`
//! wires it into `Package::open`.
//!
//! `changeset` defines `ChangeSet` (IO-REQ-22): the generic, open-ended
//! touch/structure-record log a future part-adding write primitive would
//! declare against — distinct from, and not wired into, the closed
//! `EditOpKind`-specific mechanism `crates/xenon-model/src/loss.rs`
//! already uses for the ops in `xenon_core::transaction`'s own set (see
//! that module's own doc comment for the relationship). `package_loss` consumes a `ChangeSet`
//! to run IO-A4 steps 1-5 at the container/byte layer over two whole OPC
//! packages — again a distinct, complementary piece from
//! `xenon_model::loss::detect_losses`'s XML-structural one, not a
//! replacement for it.
//!
//! `content_rel_model` is step 5's own self-contained model: a narrow,
//! `xenon-opc`-only `[Content_Types].xml`/`*.rels` row reader plus the
//! added/removed/renamed diff over those rows, standing in for SPEC-03's
//! `ContentTypeMap`/`RelEdge` types (which live one layer up, out of
//! `xenon-opc`'s reach under ARCH-REQ-1 — see that module's own doc
//! comment for why).
#![forbid(unsafe_code)]

pub mod changeset;
pub mod container;
pub mod content_rel_model;
pub mod fingerprint;
pub mod package_loss;
pub mod writer;
