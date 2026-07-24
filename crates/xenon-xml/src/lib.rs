//! xenon-xml: SPEC-03/14 hardened XML layer.
//!
//! W2 slice (zero-dependency baseline, see docs/dependency-intake.md): the
//! SEC-REQ-2 pre-parse hardening guard. The RawTree pull-parser wrapper,
//! raw-span capture and `emit_children` (SPEC-02 crate reference) land with
//! the quick-xml intake; nothing here parses into a tree.
#![forbid(unsafe_code)]

pub mod guard;
