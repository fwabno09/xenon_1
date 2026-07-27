//! xenon-xml: SPEC-03/14 hardened XML layer.
//!
//! Two W2 slices: the SEC-REQ-2 pre-parse hardening guard (`guard`) and the
//! span-preserving `RawTree` parse layer over quick-xml (`rawtree`,
//! IO-REQ-12/25) with the guard as its enforced front door. Still to come
//! here per the SPEC-02 crate reference: `emit_children` (the B.47 anchor
//! merge) when the dirty-part writer lands.
#![forbid(unsafe_code)]

pub mod guard;
pub mod rawtree;
