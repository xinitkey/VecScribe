//! The random numbers of Python and of numpy, the same ones for the same seed.
//!
//! The liveliness of handwriting comes from `random.Random`, shading and the steps of a graph from
//! `numpy.random.default_rng`. A sheet looks the same in both programs only if they draw the same numbers.

/// How many words the state of MT19937 has.
const WORDS: usize = 624;
/// The distance at which MT19937 mixes its words.
const MIDDLE: usize = 397;
/// The last row of the matrix of MT19937.
const MATRIX: u32 = 0x9908_b0df;
/// One step of the 53 bits a number between 0 and 1 has.
const STEP: f64 = 1.0 / 9_007_199_254_740_992.0;

/// `random.Random(seed)` of Python: MT19937.
///
/// # Examples
///
/// ```
/// use vecscribe_parts::random::PythonRandom;
///
/// let mut random = PythonRandom::new(0);
/// assert_eq!(random.random(), 0.8444218515250481);
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PythonRandom {
    state: [u32; WORDS],
    at: usize,
}

impl PythonRandom {
    /// The generator of a whole number. Python takes a negative seed without its sign.
    #[must_use]
    pub fn new(seed: u64) -> Self {
        let [low, high] = halves(seed);
        Self::from_words(&[low, high])
    }

    /// The generator of a seed of any size: its 32-bit words, the lowest first, without the sign.
    #[must_use]
    pub fn from_words(seed: &[u32]) -> Self {
        let used = seed.iter().rposition(|&word| word != 0).map_or(1, |last| last + 1);
        let key = seed.get(..used).unwrap_or(&[0]);
        let mut state = [0; WORDS];
        let mut last: u32 = 19_650_218;
        for (i, word) in (0_u32..).zip(&mut state) {
            if i > 0 {
                last = (last ^ (last >> 30)).wrapping_mul(1_812_433_253).wrapping_add(i);
            }
            *word = last;
        }
        let mut i = 1;
        for (j, word) in (0_u32..).zip(key).cycle().take(WORDS.max(key.len())) {
            let before = state[i - 1];
            state[i] = (state[i] ^ (before ^ (before >> 30)).wrapping_mul(1_664_525)).wrapping_add(*word).wrapping_add(j);
            i = following(&mut state, i);
        }
        for _ in 1..WORDS {
            let before = state[i - 1];
            let number = u32::try_from(i).unwrap_or_default();
            state[i] = (state[i] ^ (before ^ (before >> 30)).wrapping_mul(1_566_083_941)).wrapping_sub(number);
            i = following(&mut state, i);
        }
        state[0] = 0x8000_0000;
        Self { state, at: WORDS }
    }

    /// The next number from 0 up to, but without, 1.
    pub fn random(&mut self) -> f64 {
        let high = f64::from(self.word() >> 5);
        let low = f64::from(self.word() >> 6);
        (high * 67_108_864.0 + low) * STEP
    }

    /// The next number between `a` and `b`.
    pub fn uniform(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.random()
    }

    fn word(&mut self) -> u32 {
        if self.at == WORDS {
            self.mix();
        }
        let mut word = self.state[self.at];
        self.at += 1;
        word ^= word >> 11;
        word ^= word << 7 & 0x9d2c_5680;
        word ^= word << 15 & 0xefc6_0000;
        word ^ word >> 18
    }

    fn mix(&mut self) {
        for i in 0..WORDS {
            let joined = self.state[i] & 0x8000_0000 | self.state[(i + 1) % WORDS] & 0x7fff_ffff;
            let turned = joined >> 1 ^ if joined & 1 == 1 { MATRIX } else { 0 };
            self.state[i] = self.state[(i + MIDDLE) % WORDS] ^ turned;
        }
        self.at = 0;
    }
}

/// The place after `i`; behind the last word the first one is taken over and passed by.
fn following(state: &mut [u32; WORDS], i: usize) -> usize {
    if i + 1 < WORDS {
        return i + 1;
    }
    state[0] = state[WORDS - 1];
    1
}

/// The lower and the upper 32 bits.
fn halves(value: u64) -> [u32; 2] {
    let [a, b, c, d, e, f, g, h] = value.to_le_bytes();
    [u32::from_le_bytes([a, b, c, d]), u32::from_le_bytes([e, f, g, h])]
}

/// The multiplier of PCG64.
const MULTIPLIER: u128 = 0x2360_ed05_1fc6_5da4_4385_df64_9fcc_f645;

/// `numpy.random.default_rng(seed)`: PCG64, seeded as `SeedSequence` does it.
///
/// # Examples
///
/// ```
/// use vecscribe_parts::random::NumpyRandom;
///
/// let mut random = NumpyRandom::new(0);
/// assert_eq!(random.random(), 0.6369616873214543);
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NumpyRandom {
    state: u128,
    increment: u128,
}

impl NumpyRandom {
    /// The generator of a whole number; numpy refuses negative ones.
    #[must_use]
    pub fn new(seed: u64) -> Self {
        let [a, b, c, d] = SeedSequence::new(&halves(seed)).state();
        let start = u128::from(a) << 64 | u128::from(b);
        let stream = u128::from(c) << 64 | u128::from(d);
        let mut random = Self { state: 0, increment: stream << 1 | 1 };
        random.advance();
        random.state = random.state.wrapping_add(start);
        random.advance();
        random
    }

    /// The next number from 0 up to, but without, 1.
    pub fn random(&mut self) -> f64 {
        self.advance();
        let [low, high] = [self.state as u64, (self.state >> 64) as u64];
        let word = (low ^ high).rotate_right((self.state >> 122) as u32);
        // 53 bits fit into a float exactly
        (word >> 11) as f64 * STEP
    }

    /// The next `count` numbers from 0 up to, but without, 1.
    pub fn random_many(&mut self, count: usize) -> Vec<f64> {
        (0..count).map(|_| self.random()).collect()
    }

    /// The next number between `low` and `high`.
    ///
    /// Multiplied and added in one, as the numpy of the golden files does (arm64); elsewhere numpy rounds twice, which
    /// may change the last figure.
    pub fn uniform(&mut self, low: f64, high: f64) -> f64 {
        (high - low).mul_add(self.random(), low)
    }

    /// The next `count` numbers between `low` and `high`.
    pub fn uniform_many(&mut self, low: f64, high: f64, count: usize) -> Vec<f64> {
        (0..count).map(|_| self.uniform(low, high)).collect()
    }

    fn advance(&mut self) {
        self.state = self.state.wrapping_mul(MULTIPLIER).wrapping_add(self.increment);
    }
}

/// `numpy.random.SeedSequence` with its pool of four words.
struct SeedSequence {
    pool: [u32; 4],
}

impl SeedSequence {
    fn new(entropy: &[u32; 2]) -> Self {
        let mut hash = Hash { by: 0x43b0_d7e5, multiplier: 0x931e_8875 };
        // the words of the pool that no word of the seed fills are nought
        let mut pool = [entropy[0], entropy[1], 0, 0].map(|word| hash.of(word));
        for from in 0..pool.len() {
            for to in (0..pool.len()).filter(|&to| to != from) {
                let mixed = pool[to].wrapping_mul(0xca01_f9dd).wrapping_sub(hash.of(pool[from]).wrapping_mul(0x4973_f715));
                pool[to] = mixed ^ mixed >> 16;
            }
        }
        Self { pool }
    }

    fn state(&self) -> [u64; 4] {
        let mut hash = Hash { by: 0x8b51_f9dd, multiplier: 0x58f3_8ded };
        let mut words = self.pool.iter().cycle().map(|&word| u64::from(hash.of(word)));
        [0; 4].map(|_: u64| {
            let low = words.next().unwrap_or_default();
            words.next().unwrap_or_default() << 32 | low
        })
    }
}

/// A hash whose constant changes with every word.
struct Hash {
    by: u32,
    multiplier: u32,
}

impl Hash {
    fn of(&mut self, word: u32) -> u32 {
        let mixed = word ^ self.by;
        self.by = self.by.wrapping_mul(self.multiplier);
        let mixed = mixed.wrapping_mul(self.by);
        mixed ^ mixed >> 16
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seeds_of_many_words() {
        // 2**(32 * 700) + 12345 in Python
        let mut seed = vec![0; 701];
        seed[0] = 12345;
        seed[700] = 1;
        assert_eq!(PythonRandom::from_words(&seed).random(), 0.8585424432926546);
        assert_eq!(PythonRandom::from_words(&[5, 0, 0]), PythonRandom::new(5));
        assert_eq!(PythonRandom::from_words(&[]), PythonRandom::new(0));
    }

    #[test]
    fn numpy_multiplies_and_adds_in_one() {
        let mut random = NumpyRandom::new(3);
        let values = random.uniform_many(-0.2, 0.2, 3);
        // rounded twice it would be 0.12050978608255875
        assert_eq!(values[2], 0.12050978608255876);
    }
}
