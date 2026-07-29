//! xenon-model: SPEC-01 Document Model.
//!
//! W4 slices landed so far (SPEC-03 consumed from above, per the
//! ARCH-REQ-1 provisional edge set — this is the first crate allowed to
//! see both xenon-opc and xenon-xml): package assembly (`package`) with
//! lazy `Part.xml: OnceCell<RawTree>` (IO-REQ-13/16), the IO-A8
//! content-type map (`content_types`), the IO-A1 relationship graph
//! (`rels`), UnknownBag capture (`capture`, the B.5/B.47 parse-time
//! half), and the P0 typed tree: ObjectId derivation (`object_id`,
//! SPEC-01 §5 / B.4), the sp/pic/grpSp + txBody + xfrm types (`tree`,
//! SPEC-01 §17 subset), and the capture-driven per-part reader (`lift`,
//! DM-A1). Still to come: the attribute-lift prop tables (rPr/pPr/
//! bodyPr), cxnSp/graphicFrame, DM-A2 graph validation (partial: step 5
//! landed, `lift::check_duplicate_placeholder_idx`), and the writer.
//! `index` (`ModelIndex`) is a first, deliberately partial slice of the
//! "arena/ModelIndex" line above: id → [`tree::ShapeNode`] lookup only
//! (DM-REQ-20(c)) — see that module's own doc comment for what of
//! DM-REQ-20 still is not attempted ((a) reserve-by-estimate, (b)
//! per-slide materialize/release, both needing genuinely arena-backed
//! tree storage this crate still does not have).
#![forbid(unsafe_code)]

pub mod capture;
pub mod content_types;
pub mod diag;
pub mod index;
pub mod lift;
pub mod object_id;
pub mod package;
pub mod rels;
pub mod tree;
