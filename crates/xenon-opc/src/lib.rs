//! xenon-opc: SPEC-03 File I/O and Preservation.
//!
//! W2 slice (zero-dependency baseline, see docs/dependency-intake.md): the
//! container-level read path of IO-A5 — encrypted-envelope detection (IO-A3),
//! comment-tolerant EOCD scan, central-directory walk, traversal quarantine,
//! and the part inventory in central-directory order (IO-REQ-9 / IO-INV-5).
//! Part-content decompression (IO-A2/IO-A6) lands with the sanctioned ZIP
//! dependency intake; nothing here inflates.
#![forbid(unsafe_code)]

pub mod container;
