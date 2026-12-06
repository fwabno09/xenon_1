//! xenon-xml: SPEC-03/14 hardened XML layer.
//!
//! Four slices: the SEC-REQ-2 pre-parse hardening guard (`guard`), the
//! span-preserving `RawTree` parse layer over quick-xml (`rawtree`,
//! IO-REQ-12/25) with the guard as its enforced front door, the
//! dirty-part writer's anchor merge (`emit`, App K B.5/B.47, IO-REQ-7),
//! and the loss-free text projection (`text`, the SPEC-01 TextBody decode
//! rule) — the xml-crate surface the SPEC-02 crate reference names.
#![forbid(unsafe_code)]

pub mod emit;
pub mod guard;
pub mod rawtree;
pub mod text;
// CI trial: one comment line on a throwaway branch. It is never merged.
