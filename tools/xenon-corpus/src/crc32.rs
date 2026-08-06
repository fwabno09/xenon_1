//! Pure-Rust, dependency-free CRC-32 (ISO 3309 / ITU-T V.42, the standard
//! "CRC-32/ISO-HDLC" variant ZIP uses), needed by `zip_writer.rs` to fill
//! each local-header/central-directory entry's `crc32` field.
//!
//! Kept hand-rolled for the same reason `sha256.rs` is: this crate is
//! zero-third-party-dependency by design (see that module's doc comment),
//! and correctness here is pinned against the standard published check
//! value below, not asserted by inspection alone.

/// Builds the standard reflected CRC-32 lookup table (polynomial
/// 0xEDB88320, the bit-reversed form of the IEEE 802.3 polynomial
/// 0x04C11DB7).
const fn build_table() -> [u32; 256] {
    let mut table = [0u32; 256];
    let mut i = 0;
    while i < 256 {
        let mut c = i as u32;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 != 0 {
                0xEDB8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
            k += 1;
        }
        table[i] = c;
        i += 1;
    }
    table
}

const TABLE: [u32; 256] = build_table();

/// Computes the CRC-32 (ZIP/ISO-HDLC variant) of `data`.
pub fn crc32(data: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &byte in data {
        let idx = ((crc ^ byte as u32) & 0xFF) as usize;
        crc = TABLE[idx] ^ (crc >> 8);
    }
    crc ^ 0xFFFF_FFFF
}

#[cfg(test)]
mod tests {
    use super::*;

    // The standard published CRC-32 check value: crc32("123456789") ==
    // 0xCBF43926 -- independent of anything this project computed itself
    // (used across countless CRC-32 implementations as the canonical
    // self-test vector).
    #[test]
    fn standard_check_value() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn empty_input_is_zero() {
        assert_eq!(crc32(b""), 0);
    }

    #[test]
    fn known_short_vector() {
        // Widely reproduced reference value for the ASCII byte 'a'.
        assert_eq!(crc32(b"a"), 0xE8B7_BE43);
    }

    #[test]
    fn different_inputs_differ() {
        assert_ne!(crc32(b"foo"), crc32(b"bar"));
    }
}
