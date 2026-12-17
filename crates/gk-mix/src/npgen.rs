//! numpy `np.random.default_rng(seed)` in pure Rust: SeedSequence, PCG64 (DXSM output) and the
//! bounded integer draw behind `Generator.integers(n)` and `Generator.choice(list)`.
//!
//! The library mixer's sequencer (`automixer/mixers/library_mixer.py`, `features.next_cluster`)
//! draws from this generator, so the grain order of `lib sim|con` can only be reproduced exactly
//! with it. The oracle's `tests/reference/rng_golden.json` (numpy 2.4.6) pins the draws.
//!
//! Algorithms follow numpy's `bit_generator/bit_generator.pyx` (SeedSequence), `pcg64.c` (PCG64 is
//! the XSL-RR variant; PCG64DXSM is a different generator) and
//! `_bounded_integers.pyx` (Lemire with a 32-bit range, `next_uint32` taking the low half first).

const INIT_A: u32 = 0x43b0_d7e5;
const MULT_A: u32 = 0x931e_8875;
const INIT_B: u32 = 0x8b51_f9dd;
const MULT_B: u32 = 0x58f3_8ded;
const MIX_MULT_L: u32 = 0xca01_f9dd;
const MIX_MULT_R: u32 = 0x4973_f715;
const XSHIFT: u32 = 16;
const POOL: usize = 4;

const PCG_MULT: u128 = 0x2360_ED05_1FC6_5DA4_4385_DF64_9FCC_F645;

fn hashmix(value: u32, hash_const: &mut u32) -> u32 {
    let mut v = value ^ *hash_const;
    *hash_const = hash_const.wrapping_mul(MULT_A);
    v = v.wrapping_mul(*hash_const);
    v ^ (v >> XSHIFT)
}

fn mix(x: u32, y: u32) -> u32 {
    let r = MIX_MULT_L
        .wrapping_mul(x)
        .wrapping_sub(MIX_MULT_R.wrapping_mul(y));
    r ^ (r >> XSHIFT)
}

/// numpy `SeedSequence(seed).generate_state(n_words)` with `dtype=uint32`, for a non-negative
/// integer seed (its 32-bit words, least significant first).
fn seed_sequence_state(seed: u64, n_words: usize) -> Vec<u32> {
    let mut entropy = vec![seed as u32];
    if seed >> 32 != 0 {
        entropy.push((seed >> 32) as u32);
    }
    let mut pool = [0u32; POOL];
    let mut hash_const = INIT_A;
    for (i, slot) in pool.iter_mut().enumerate() {
        let v = entropy.get(i).copied().unwrap_or(0);
        *slot = hashmix(v, &mut hash_const);
    }
    for i_src in 0..POOL {
        for i_dst in 0..POOL {
            if i_src != i_dst {
                let h = hashmix(pool[i_src], &mut hash_const);
                pool[i_dst] = mix(pool[i_dst], h);
            }
        }
    }
    let mut out = Vec::with_capacity(n_words);
    let mut hash_const = INIT_B;
    for i in 0..n_words {
        let mut d = pool[i % POOL] ^ hash_const;
        hash_const = hash_const.wrapping_mul(MULT_B);
        d = d.wrapping_mul(hash_const);
        out.push(d ^ (d >> XSHIFT));
    }
    out
}

/// numpy `np.random.default_rng(seed)`: PCG64 seeded from SeedSequence.
#[derive(Clone, Debug)]
pub struct DefaultRng {
    state: u128,
    inc: u128,
    has_uint32: bool,
    uinteger: u32,
}

impl DefaultRng {
    pub fn new(seed: u64) -> Self {
        let w = seed_sequence_state(seed, 8);
        let word64 = |i: usize| (w[2 * i] as u64) | ((w[2 * i + 1] as u64) << 32);
        let initstate = ((word64(0) as u128) << 64) | word64(1) as u128;
        let initseq = ((word64(2) as u128) << 64) | word64(3) as u128;
        let mut rng = DefaultRng {
            state: 0,
            inc: (initseq << 1) | 1,
            has_uint32: false,
            uinteger: 0,
        };
        rng.step();
        rng.state = rng.state.wrapping_add(initstate);
        rng.step();
        rng
    }

    fn step(&mut self) {
        self.state = self.state.wrapping_mul(PCG_MULT).wrapping_add(self.inc);
    }

    /// numpy PCG64 (`pcg_setseq_128_xsl_rr_64`) `next64`: step, then XSL-RR output of the new state.
    fn next_u64(&mut self) -> u64 {
        self.step();
        let v = ((self.state >> 64) as u64) ^ (self.state as u64);
        let rot = (self.state >> 122) as u32;
        v.rotate_right(rot)
    }

    /// numpy `next_uint32`: the low half of a 64-bit output first, the high half on the next call.
    pub fn next_u32(&mut self) -> u32 {
        if self.has_uint32 {
            self.has_uint32 = false;
            return self.uinteger;
        }
        let next = self.next_u64();
        self.has_uint32 = true;
        self.uinteger = (next >> 32) as u32;
        next as u32
    }

    /// `Generator.integers(n)` for `0 <= result < n` (n >= 1): numpy's buffered Lemire method on
    /// 32-bit draws (`buffered_bounded_lemire_uint32`, range `n` exclusive).
    pub fn integers(&mut self, n: u32) -> u32 {
        assert!(n >= 1, "integers bound must be positive");
        // numpy's bounded draw returns `low` without touching the bit generator when the range is 0.
        if n == 1 {
            return 0;
        }
        let mut m = (self.next_u32() as u64) * (n as u64);
        let mut leftover = (m & 0xffff_ffff) as u32;
        if leftover < n {
            let threshold = n.wrapping_neg() % n;
            while leftover < threshold {
                m = (self.next_u32() as u64) * (n as u64);
                leftover = (m & 0xffff_ffff) as u32;
            }
        }
        (m >> 32) as u32
    }

    /// numpy `Generator.random()`: 53-bit double in [0, 1) from one 64-bit draw.
    pub fn next_f64(&mut self) -> f64 {
        ((self.next_u64() >> 11) as f64) * (1.0 / 9007199254740992.0)
    }

    /// `Generator.choice(n, p=weights)` (replace=True): numpy's inverse-CDF draw. The cumulative
    /// sum is normalised by its last entry, one double is drawn, and the index is
    /// `searchsorted(cdf, u, side="right")`.
    pub fn choice_weighted(&mut self, weights: &[f64]) -> usize {
        let mut cdf = Vec::with_capacity(weights.len());
        let mut acc = 0.0f64;
        for &w in weights {
            acc += w;
            cdf.push(acc);
        }
        let last = *cdf.last().expect("choice over an empty weight list");
        for c in cdf.iter_mut() {
            *c /= last;
        }
        let u = self.next_f64();
        // side="right": first index whose cdf value is strictly greater than u.
        cdf.partition_point(|&c| c <= u)
    }

    /// `Generator.choice(a)` with replace=True over a sequence of `len` items: the index drawn
    /// by `integers(len)`.
    pub fn choice_index(&mut self, len: u32) -> u32 {
        self.integers(len)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Values copied from tests/reference/rng_golden.json (oracle, numpy 2.4.6). Exact equality.
    #[test]
    fn integers_match_numpy_golden() {
        let cases: &[(u64, u32, [u32; 8])] = &[
            (0, 2, [1, 1, 1, 0, 0, 0, 0, 0]),
            (0, 6, [5, 3, 3, 1, 1, 0, 0, 0]),
            (0, 7, [5, 4, 3, 1, 2, 0, 0, 0]),
            (0, 50, [42, 31, 25, 13, 15, 2, 3, 0]),
            (1, 2, [0, 1, 1, 1, 0, 0, 1, 1]),
            (1, 6, [2, 3, 4, 5, 0, 0, 4, 5]),
            (1, 7, [3, 3, 5, 6, 0, 1, 5, 6]),
            (1, 50, [23, 25, 37, 47, 1, 7, 41, 47]),
        ];
        for &(seed, n, want) in cases {
            let mut rng = DefaultRng::new(seed);
            let got: Vec<u32> = (0..8).map(|_| rng.integers(n)).collect();
            assert_eq!(got, want.to_vec(), "seed {seed} integers({n})");
        }
    }

    // Scratch numpy 2.4.6 run (not yet an oracle golden): default_rng(0).random() and the
    // weighted choice used by features.next_cluster. Oracle to pin these in a golden.
    #[test]
    fn weighted_choice_matches_numpy_p() {
        // Scratch numpy: default_rng(1).choice(3, p=[.5,.3,.2]) x8.
        let mut rng = DefaultRng::new(1);
        let got: Vec<usize> = (0..8)
            .map(|_| rng.choice_weighted(&[0.5, 0.3, 0.2]))
            .collect();
        assert_eq!(got, vec![1, 2, 0, 2, 0, 0, 2, 0]);
    }

    #[test]
    fn next_f64_matches_numpy_random() {
        let mut rng = DefaultRng::new(0);
        assert_eq!(rng.next_f64(), 0.6369616873214543);
    }

    #[test]
    fn choice_matches_numpy_golden() {
        let cases: &[(u64, u32, [u32; 8])] = &[
            (0, 3, [2, 1, 1, 0, 0, 0, 0, 0]),
            (0, 9, [7, 5, 4, 2, 2, 0, 0, 0]),
            (1, 3, [1, 1, 2, 2, 0, 0, 2, 2]),
            (1, 9, [4, 4, 6, 8, 0, 1, 7, 8]),
        ];
        for &(seed, m, want) in cases {
            let mut rng = DefaultRng::new(seed);
            let got: Vec<u32> = (0..8).map(|_| rng.choice_index(m)).collect();
            assert_eq!(got, want.to_vec(), "seed {seed} choice(m={m})");
        }
    }
}
