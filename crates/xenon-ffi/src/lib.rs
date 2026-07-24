//! xenon-ffi: the 14-symbol C ABI (SPEC-07, Appendix L C.7).
//! The ONLY crate where `unsafe` is permitted (slot registry + buffer handoff);
//! every unsafe block carries the safety-comment template (App H PR checklist).
#![deny(unsafe_code)] // flipped to allow-with-comments when the registry lands (W2)
