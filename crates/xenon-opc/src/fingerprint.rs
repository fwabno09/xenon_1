//! IO-REQ-23 — input SHA-256 fingerprint (SPEC-03 §"Detailed
//! responsibilities": xenon-opc `Emits`... "input SHA-256 fingerprint
//! (IO-REQ-23)"; §"Preservation & fingerprint": "input SHA-256 into report
//! envelope + D19 fingerprint"; Appendix E's report JSON schema names the
//! resulting field `input_sha256` directly, `// IO-REQ-23`).
//!
//! Scope: this module hashes bytes. It has no ZIP/OPC knowledge and no XML
//! knowledge — the same "byte stream only" posture `container.rs` already
//! holds — because the fingerprint's whole point is to identify *which
//! bytes were opened*, before any interpretation, repair, or
//! normalization could have changed what "the input" even means. A caller
//! that hashes a decoded, re-serialized, or partial form has defeated the
//! feature: two different files could then report the same fingerprint
//! (a false "these are the same input" claim to whatever report reads the
//! envelope), or one file could report two different fingerprints across
//! runs (breaking the SPEC-12 idempotency property the traceability table
//! cites this requirement against — "repeated serialization of an
//! unchanged engine is byte-identical" needs a stable input identity to
//! compare against in the first place).

use sha2::{Digest, Sha256};

/// SHA-256 of `bytes`, exactly as given, rendered as 64 lowercase hex
/// characters — the same canonical hex-rendering convention
/// `xenon_model::object_id::ObjectId::to_hex` already uses for its own
/// (truncated) SHA-256 digests, so every hex-rendered hash in this
/// codebase reads the same way.
///
/// Callers own the "before any interpretation" contract: pass the entire
/// original byte stream (e.g. the whole file as read from disk), never a
/// decompressed part, a re-assembled/rewritten form, or a truncated
/// prefix/suffix of it. This function itself has no way to enforce that —
/// it only hashes what it is given — which is exactly why it takes a
/// plain `&[u8]` rather than, say, a `PartInventory`: there is no
/// container-level type here that could smuggle in "the interpreted
/// form" by accident.
pub fn input_sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for byte in digest {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    /// NIST/well-known SHA-256 test vector, independently cross-checked
    /// against GNU coreutils `sha256sum` (a separate implementation from
    /// the RustCrypto `sha2` crate this module wraps) rather than trusted
    /// from memory: `printf '' | sha256sum`.
    #[test]
    fn known_vector_empty_input() {
        assert_eq!(
            input_sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
    }

    /// NIST/well-known SHA-256 test vector ("abc"), same independent
    /// cross-check via `printf 'abc' | sha256sum`.
    #[test]
    fn known_vector_abc() {
        assert_eq!(
            input_sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    /// The fingerprint's entire value is being sensitive to every byte of
    /// the input, including ones a lazy/off-by-one implementation might
    /// drop (the last byte, in particular — a truncated `&bytes[..n-1]`
    /// slice is a classic copy-paste-range bug and would still produce
    /// *a* hash, just the wrong one, so only a test that flips exactly
    /// the last byte and demands a different digest catches it).
    #[test]
    fn sensitive_to_the_last_byte() {
        let a: Vec<u8> = (0u8..64).collect();
        let mut b = a.clone();
        *b.last_mut().unwrap() ^= 0x01;
        assert_ne!(input_sha256_hex(&a), input_sha256_hex(&b));
    }

    /// The fingerprint's other direction: appending bytes (e.g. a longer
    /// input that happens to share every one of the shorter input's
    /// leading bytes) must not collide with the shorter input's own
    /// fingerprint — catches an implementation that, say, only hashes a
    /// fixed-size prefix.
    #[test]
    fn sensitive_to_appended_bytes() {
        let a: Vec<u8> = (0u8..64).collect();
        let mut b = a.clone();
        b.push(0xFF);
        assert_ne!(input_sha256_hex(&a), input_sha256_hex(&b));
    }

    /// D19/SPEC-12 idempotency: the same bytes always fingerprint the
    /// same way, however many times it's computed.
    #[test]
    fn deterministic_across_repeated_calls() {
        let bytes: Vec<u8> = (0u8..=255).cycle().take(4096).collect();
        let first = input_sha256_hex(&bytes);
        let second = input_sha256_hex(&bytes);
        assert_eq!(first, second);
    }
}
