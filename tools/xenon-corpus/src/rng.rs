//! Deterministic, dependency-free pseudo-random source for CO-REQ-9's
//! synthetic fixture generator ("A seeded, deterministic generator...
//! Same seed => byte-identical fixture").
//!
//! This is the standard SplitMix64 generator (Steele, Lea, Flood 2014):
//! chosen because it needs no external crate, has a tiny, easy-to-audit
//! body, and -- critically for CO-REQ-9 -- is a pure function of its
//! `u64` state with no hidden inputs (no `SystemTime::now()`, no OS
//! entropy, no `HashMap` iteration order). Given the same seed it always
//! produces the same sequence, on any machine, forever; that is the whole
//! determinism contract this module exists to provide.

/// A SplitMix64 pseudo-random sequence, seeded once and then advanced by
/// [`Rng::next_u64`]. Two `Rng`s constructed with the same seed and driven
/// by the same call sequence always produce identical output -- this is
/// the property `generator.rs` depends on for byte-identical fixtures.
#[derive(Debug, Clone)]
pub struct Rng {
    state: u64,
}

impl Rng {
    /// Golden-ratio increment, the constant SplitMix64 defines.
    const GAMMA: u64 = 0x9E37_79B9_7F4A_7C15;

    pub fn new(seed: u64) -> Self {
        Rng { state: seed }
    }

    /// Advances the generator and returns the next pseudo-random `u64`.
    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(Self::GAMMA);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// A pseudo-random value in `0..bound` (0 when `bound == 0`, so callers
    /// indexing an empty slice get a harmless 0 rather than a division
    /// panic -- callers with a non-empty slice invariant should assert it
    /// themselves rather than rely on this fallback).
    pub fn next_range(&mut self, bound: u64) -> u64 {
        if bound == 0 {
            return 0;
        }
        self.next_u64() % bound
    }

    /// Convenience wrapper for indexing a non-empty slice of length `len`.
    pub fn next_index(&mut self, len: usize) -> usize {
        self.next_range(len as u64) as usize
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn same_seed_same_sequence() {
        let mut a = Rng::new(42);
        let mut b = Rng::new(42);
        let seq_a: Vec<u64> = (0..20).map(|_| a.next_u64()).collect();
        let seq_b: Vec<u64> = (0..20).map(|_| b.next_u64()).collect();
        assert_eq!(seq_a, seq_b);
    }

    #[test]
    fn different_seeds_diverge() {
        let mut a = Rng::new(1);
        let mut b = Rng::new(2);
        let seq_a: Vec<u64> = (0..20).map(|_| a.next_u64()).collect();
        let seq_b: Vec<u64> = (0..20).map(|_| b.next_u64()).collect();
        assert_ne!(seq_a, seq_b);
    }

    #[test]
    fn next_range_is_bounded() {
        let mut r = Rng::new(7);
        for _ in 0..1000 {
            let v = r.next_range(5);
            assert!(v < 5, "value {v} out of bounds");
        }
    }

    #[test]
    fn next_range_zero_bound_never_panics() {
        let mut r = Rng::new(7);
        assert_eq!(r.next_range(0), 0);
    }

    #[test]
    fn next_index_bounded_by_len() {
        let mut r = Rng::new(99);
        let slice = ["a", "b", "c"];
        for _ in 0..100 {
            let i = r.next_index(slice.len());
            assert!(i < slice.len());
        }
    }
}
