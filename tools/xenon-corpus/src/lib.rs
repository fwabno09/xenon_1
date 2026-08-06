//! `xenon-corpus` -- SPEC-13 (Corpus & Oracle Infrastructure) tooling:
//! CO-REQ-8's manifest schema and the CI-enforceable check that "the
//! manifest set is the corpus" (every fixture has a valid manifest, every
//! manifest's claims match the real bytes on disk), plus CO-REQ-9's
//! synthetic fixture generator (`generator.rs`, backed by a dependency-free
//! ZIP/OPC writer in `zip_writer.rs` and a deterministic PRNG in `rng.rs`).
//!
//! This crate is deliberately **not** a member of the root engine
//! workspace (see `Cargo.toml`'s own doc comment and spec13.tex's
//! "Harness-vs-engine separation" section): corpus/oracle tooling lives in
//! `tools/`, runs on dev/CI machines, and produces data (manifests,
//! expectation files) that engine crates read as plain fixture data --
//! never the other way around.
#![forbid(unsafe_code)]

pub mod corpus;
pub mod crc32;
pub mod generator;
pub mod json;
pub mod manifest;
pub mod rng;
pub mod sha256;
pub mod zip_writer;
