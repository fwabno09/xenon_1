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
#![forbid(unsafe_code)]

pub mod container;
pub mod writer;
