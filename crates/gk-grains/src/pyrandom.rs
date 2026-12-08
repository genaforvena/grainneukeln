//! Python's `random` module (MT19937 with CPython's seeding and draw rules), so that the quantized
//! mixer's `random.choice` / `random.randint` / `random.random` stream can be reproduced.
//!
//! Not wired into any render yet: rw and the seeded mixers keep their own generator (`gk-grains`).
//! The quantized mixer (`m q`) is the first caller. Pure std, no dependency.
//!
//! Reference values are from `python3 -I` (CPython 3), see the tests.

use std::sync::atomic::{AtomicBool, Ordering};

const N: usize = 624;

/// Set once this process has already imported `librosa.effects` in the Python it models: later seeds start with
/// the word already spent. The TUI's Run panel (and the pult) render each mix in a new CLI process, but Python
/// renders them all in one process, so the TUI passes `--effects-imported` after its first render.
static EFFECTS_IMPORTED: AtomicBool = AtomicBool::new(false);

/// Model a Python process whose `librosa.effects` is already imported: every [`PyRandom::seed`] after this call
/// draws no import word. Process-wide, as the Python process is.
pub fn mark_effects_imported() {
    EFFECTS_IMPORTED.store(true, Ordering::Relaxed);
}
const M: usize = 397;

/// Python-compatible Mersenne Twister.
#[derive(Clone, Debug)]
pub struct PyRandom {
    mt: [u32; N],
    index: usize,
    /// True until the first `librosa.effects` import of this process has consumed its one word (see
    /// [`PyRandom::consume_effects_import`]). Set by [`PyRandom::seed`], which models a fresh Python process.
    effects_import_pending: bool,
}

impl PyRandom {
    /// `random.seed(seed)` for a non-negative integer seed (CPython splits |seed| into 32-bit words,
    /// little-endian, and runs init_by_array; seed 0 uses the single word 0).
    pub fn seed(seed: u64) -> Self {
        let mut key: Vec<u32> = Vec::new();
        let mut s = seed;
        while s > 0 {
            key.push((s & 0xffff_ffff) as u32);
            s >>= 32;
        }
        if key.is_empty() {
            key.push(0);
        }
        let mut r = Self::init_by_array(&key);
        r.effects_import_pending = !EFFECTS_IMPORTED.load(Ordering::Relaxed);
        r
    }

    /// `np.random.seed(seed)` / `RandomState(seed)` for an integer seed: numpy's legacy seeding
    /// is init_genrand on the 32-bit seed (not Python's init_by_array).
    pub fn numpy_seed(seed: u32) -> Self {
        Self {
            mt: Self::init_genrand(seed),
            index: N,
            effects_import_pending: false,
        }
    }

    /// numpy legacy `random_interval(max)`: uniform in `0..=max` by masked rejection over 32-bit
    /// draws (the draw scheme behind `RandomState.shuffle` and `permutation`).
    pub fn numpy_interval(&mut self, max: u32) -> u32 {
        let mut mask = max;
        mask |= mask >> 1;
        mask |= mask >> 2;
        mask |= mask >> 4;
        mask |= mask >> 8;
        mask |= mask >> 16;
        loop {
            let v = self.next_u32() & mask;
            if v <= max {
                return v;
            }
        }
    }

    fn init_genrand(s: u32) -> [u32; N] {
        let mut mt = [0u32; N];
        mt[0] = s;
        for i in 1..N {
            let prev = mt[i - 1];
            mt[i] = 1812433253u32
                .wrapping_mul(prev ^ (prev >> 30))
                .wrapping_add(i as u32);
        }
        mt
    }

    fn init_by_array(key: &[u32]) -> Self {
        let mut mt = Self::init_genrand(19_650_218);
        let (mut i, mut j) = (1usize, 0usize);
        let mut k = if N > key.len() { N } else { key.len() };
        while k > 0 {
            let prev = mt[i - 1];
            mt[i] = (mt[i] ^ (prev ^ (prev >> 30)).wrapping_mul(1664525))
                .wrapping_add(key[j])
                .wrapping_add(j as u32);
            i += 1;
            j += 1;
            if i >= N {
                mt[0] = mt[N - 1];
                i = 1;
            }
            if j >= key.len() {
                j = 0;
            }
            k -= 1;
        }
        k = N - 1;
        while k > 0 {
            let prev = mt[i - 1];
            mt[i] = (mt[i] ^ (prev ^ (prev >> 30)).wrapping_mul(1566083941)).wrapping_sub(i as u32);
            i += 1;
            if i >= N {
                mt[0] = mt[N - 1];
                i = 1;
            }
            k -= 1;
        }
        mt[0] = 0x8000_0000;
        Self {
            mt,
            index: N,
            effects_import_pending: false,
        }
    }

    fn regenerate(&mut self) {
        for kk in 0..N {
            let y = (self.mt[kk] & 0x8000_0000) | (self.mt[(kk + 1) % N] & 0x7fff_ffff);
            let mut v = self.mt[(kk + M) % N] ^ (y >> 1);
            if y & 1 != 0 {
                v ^= 0x9908_b0df;
            }
            self.mt[kk] = v;
        }
        self.index = 0;
    }

    /// `random.getrandbits(32)`.
    pub fn next_u32(&mut self) -> u32 {
        if self.index >= N {
            self.regenerate();
        }
        let mut y = self.mt[self.index];
        self.index += 1;
        y ^= y >> 11;
        y ^= (y << 7) & 0x9d2c_5680;
        y ^= (y << 15) & 0xefc6_0000;
        y ^= y >> 18;
        y
    }

    /// The one word that Python's first `librosa.effects` import draws from the global `random` (the lazy
    /// `librosa.effects` attribute loads the module on first use inside `change_audioseg_tempo`). Measured:
    /// `import librosa.effects` moves the Mersenne state by exactly one `getrandbits(32)`, and numpy's
    /// global RNG is untouched. Consumed at most once per seeded process, on the first tempo change.
    pub fn consume_effects_import(&mut self) {
        if self.effects_import_pending {
            self.effects_import_pending = false;
            self.next_u32();
        }
    }

    /// `random.getrandbits(k)` for 1 <= k <= 32.
    pub fn getrandbits(&mut self, k: u32) -> u32 {
        debug_assert!((1..=32).contains(&k));
        self.next_u32() >> (32 - k)
    }

    /// `random.random()`: a float in [0, 1) with 53 bits.
    pub fn random(&mut self) -> f64 {
        let a = (self.next_u32() >> 5) as f64;
        let b = (self.next_u32() >> 6) as f64;
        (a * 67_108_864.0 + b) * (1.0 / 9_007_199_254_740_992.0)
    }

    /// CPython `_randbelow_with_getrandbits(n)`: uniform in 0..n, rejection on n.bit_length() bits.
    /// Panics on n == 0, as Python raises.
    pub fn randbelow(&mut self, n: u64) -> u64 {
        assert!(n > 0, "randbelow needs n > 0");
        let k = 64 - n.leading_zeros();
        if k <= 32 {
            let mut r = self.getrandbits(k) as u64;
            while r >= n {
                r = self.getrandbits(k) as u64;
            }
            r
        } else {
            let mut r = self.getrandbits_wide(k);
            while r >= n {
                r = self.getrandbits_wide(k);
            }
            r
        }
    }

    /// `getrandbits(k)` for 33 <= k <= 64: CPython takes 32-bit words least significant first.
    fn getrandbits_wide(&mut self, k: u32) -> u64 {
        let mut result: u64 = 0;
        let mut shift = 0u32;
        let mut left = k;
        while left > 0 {
            let take = left.min(32);
            let word = (self.next_u32() >> (32 - take)) as u64;
            result |= word << shift;
            shift += 32;
            left -= take;
        }
        result
    }

    /// `random.choice(seq)` on a non-empty sequence: returns the index that Python would pick.
    pub fn choice_index(&mut self, len: usize) -> usize {
        self.randbelow(len as u64) as usize
    }

    /// `random.randint(a, b)` (inclusive), for a <= b.
    pub fn randint(&mut self, a: i64, b: i64) -> i64 {
        assert!(a <= b, "randint needs a <= b");
        let width = (b - a) as u64 + 1;
        a + self.randbelow(width) as i64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Python reference (python3 -I): random.seed(0); random.random() x3.
    #[test]
    fn effects_import_consumes_one_word_once_per_seeded_process() {
        // Python: `import librosa.effects` after `random.seed(0)` advances the state by exactly one word
        // (measured with the project venv); a second import in the same process draws nothing.
        let mut a = PyRandom::seed(0);
        let mut b = PyRandom::seed(0);
        a.consume_effects_import();
        b.next_u32();
        assert_eq!(a.next_u32(), b.next_u32());
        a.consume_effects_import();
        assert_eq!(a.next_u32(), b.next_u32());
        let mut c = PyRandom::numpy_seed(0);
        let mut d = PyRandom::numpy_seed(0);
        c.consume_effects_import();
        assert_eq!(c.next_u32(), d.next_u32());
    }

    #[test]
    fn random_matches_python_seed0() {
        let mut r = PyRandom::seed(0);
        assert_eq!(r.random(), 0.8444218515250481);
        assert_eq!(r.random(), 0.7579544029403025);
        assert_eq!(r.random(), 0.420571580830845);
    }

    // Python reference: random.seed(42); random.random().
    #[test]
    fn random_matches_python_seed42() {
        let mut r = PyRandom::seed(42);
        assert_eq!(r.random(), 0.6394267984578837);
    }

    // Python reference: random.seed(12345678901234567890) (two 32-bit key words); random.random().
    #[test]
    fn random_matches_python_two_word_seed() {
        let mut r = PyRandom::seed(12_345_678_901_234_567_890);
        assert_eq!(r.random(), 0.5120180983871961);
    }

    // Python reference: random.seed(0); [random.choice(range(10)) for _ in range(5)],
    // then random.randint(0, 100), then random.getrandbits(32).
    #[test]
    fn choice_randint_getrandbits_match_python_seed0() {
        let mut r = PyRandom::seed(0);
        let picks: Vec<usize> = (0..5).map(|_| r.choice_index(10)).collect();
        assert_eq!(picks, vec![6, 6, 0, 4, 8]);
        assert_eq!(r.randint(0, 100), 62);
        assert_eq!(r.getrandbits(32), 1_739_178_872);
    }

    // Python reference: random.seed(42); random.random(); randint(0, 1000) = 25; choice('abcde') = 'c' (index 2).
    #[test]
    fn randint_and_choice_match_python_seed42() {
        let mut r = PyRandom::seed(42);
        let _ = r.random();
        assert_eq!(r.randint(0, 1000), 25);
        assert_eq!(r.choice_index(5), 2);
    }

    #[test]
    fn randbelow_stays_in_range() {
        let mut r = PyRandom::seed(7);
        for n in [1u64, 2, 3, 7, 1000, 1 << 40] {
            for _ in 0..200 {
                assert!(r.randbelow(n) < n);
            }
        }
    }
}
