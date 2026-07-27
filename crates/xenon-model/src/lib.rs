//! xenon-model: SPEC-01 Document Model.
//!
//! W4 slice landed so far (SPEC-03 consumed from above, per the ARCH-REQ-1
//! provisional edge set — this is the first crate allowed to see both
//! xenon-opc and xenon-xml): package assembly (`package`) with lazy
//! `Part.xml: OnceCell<RawTree>` (IO-REQ-13/16), the IO-A8 content-type
//! map (`content_types`), the IO-A1 relationship graph (`rels`), and
//! UnknownBag capture (`capture`, the B.5/B.47 parse-time half). The
//! typed tree, per-part lift readers, and ObjectId derivation (SPEC-01)
//! are still to come.
#![forbid(unsafe_code)]

pub mod capture;
pub mod content_types;
pub mod diag;
pub mod package;
pub mod rels;
