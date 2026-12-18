//! Deterministic random numbers: xoshiro256** seeded through splitmix64.
//!
//! Written from the public algorithm descriptions by Blackman and Vigna (public domain).
//! Uses only wrapping integer arithmetic on `u64`, so results are identical on every
//! platform, including WebAssembly.

use serde::{Deserialize, Serialize};

fn splitmix64(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rng {
    s: [u64; 4],
}

impl Rng {
    pub fn new(seed: u64) -> Rng {
        let mut sm = seed;
        let s = [
            splitmix64(&mut sm),
            splitmix64(&mut sm),
            splitmix64(&mut sm),
            splitmix64(&mut sm),
        ];
        Rng { s }
    }

    /// Rebuild a generator from saved state words. `None` for the all-zero state, which the
    /// algorithm can never reach and which would only ever produce zeros.
    pub fn from_state_words(s: [u64; 4]) -> Option<Rng> {
        if s == [0; 4] { None } else { Some(Rng { s }) }
    }

    /// The four state words (used to fingerprint a game state for replay checks).
    pub fn state_words(&self) -> [u64; 4] {
        self.s
    }

    pub fn next_u64(&mut self) -> u64 {
        let result = self.s[1].wrapping_mul(5).rotate_left(7).wrapping_mul(9);
        let t = self.s[1] << 17;
        self.s[2] ^= self.s[0];
        self.s[3] ^= self.s[1];
        self.s[1] ^= self.s[2];
        self.s[0] ^= self.s[3];
        self.s[2] ^= t;
        self.s[3] = self.s[3].rotate_left(45);
        result
    }

    /// Uniform number in `0..n` (rejection sampling, no modulo bias). `n` must be > 0.
    pub fn below(&mut self, n: u64) -> u64 {
        assert!(n > 0, "Rng::below(0)");
        let threshold = n.wrapping_neg() % n;
        loop {
            let x = self.next_u64();
            if x >= threshold {
                return x % n;
            }
        }
    }

    /// Fisher-Yates shuffle.
    pub fn shuffle<T>(&mut self, items: &mut [T]) {
        let n = items.len();
        for i in (1..n).rev() {
            let j = self.below(i as u64 + 1) as usize;
            items.swap(i, j);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splitmix_known_value() {
        // First output of splitmix64 seeded with 0 (published reference value).
        let mut s = 0u64;
        assert_eq!(splitmix64(&mut s), 0xe220_a839_7b1d_cdaf);
    }

    #[test]
    fn same_seed_same_stream() {
        let mut a = Rng::new(42);
        let mut b = Rng::new(42);
        for _ in 0..100 {
            assert_eq!(a.next_u64(), b.next_u64());
        }
        assert_ne!(Rng::new(1).next_u64(), Rng::new(2).next_u64());
    }

    #[test]
    fn golden_values_are_stable() {
        // Regression guard with hard-coded expected values: if these change, every
        // recorded replay breaks. Taken from this implementation (see PROVENANCE.md); the
        // seed-0 first output below was also computed by hand from the published
        // splitmix64 outputs and the xoshiro256** output formula.
        let mut r = Rng::new(12345);
        assert_eq!(
            [r.next_u64(), r.next_u64(), r.next_u64()],
            [0xbe6a_3637_4160_d49b, 0x214a_aa06_37a6_88c6, 0xf69d_16de_9954_d388]
        );
        assert_eq!(Rng::new(0).next_u64(), 0x99ec_5f36_cb75_f2b4);
        let mut x: Vec<u32> = (0..10).collect();
        Rng::new(7).shuffle(&mut x);
        assert_eq!(x, vec![8, 3, 9, 0, 7, 2, 1, 6, 5, 4]);
        assert_eq!(Rng::new(0).below(1000), 0x99ec_5f36_cb75_f2b4 % 1000, "below() agrees with a plain modulo when no rejection happens");
    }

    #[test]
    fn below_is_in_range() {
        let mut r = Rng::new(9);
        for n in 1..50u64 {
            for _ in 0..20 {
                assert!(r.below(n) < n);
            }
        }
    }
}
