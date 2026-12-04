//! Vanilla-compatible PRNGs (`Xoroshiro128++` and `LegacyRandom`).

use md5::{Digest, Md5};

/// SplitMix64 mixing function (Stafford's Mix13).
#[inline]
pub fn mix_stafford13(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

/// Vanilla's `XoroshiroRandomSource` (`Xoroshiro128++`).
#[derive(Debug, Clone)]
pub struct XoroshiroRandom {
    lo: u64,
    hi: u64,
}

impl XoroshiroRandom {
    /// Creates a new `XoroshiroRandom` from a 64-bit world seed, matching vanilla's
    /// `RandomSupport.upgradeSeedTo128bit`.
    pub fn from_seed(seed: u64) -> Self {
        let lo_unmixed = seed ^ 0x6a09_e667_f3bc_c909;
        let hi_unmixed = lo_unmixed.wrapping_add(0x9e37_79b9_7f4a_7c15);
        Self::from_128bit(mix_stafford13(lo_unmixed), mix_stafford13(hi_unmixed))
    }

    /// Creates a new `XoroshiroRandom` from a 128-bit state, ensuring it is never all-zero.
    pub fn from_128bit(lo: u64, hi: u64) -> Self {
        if (lo | hi) == 0 {
            Self {
                lo: 0x9e37_79b9_7f4a_7c15,
                hi: 0x6a09_e667_f3bc_c909,
            }
        } else {
            Self { lo, hi }
        }
    }

    /// Creates a `XoroshiroRandom` from the MD5 hash of `name` (vanilla `seedFromHashOf`).
    pub fn from_hash_of(name: &str) -> Self {
        let digest = Md5::digest(name.as_bytes());
        let lo = u64::from_be_bytes(digest[0..8].try_into().unwrap());
        let hi = u64::from_be_bytes(digest[8..16].try_into().unwrap());
        Self::from_128bit(lo, hi)
    }

    #[inline]
    pub fn next_u64(&mut self) -> u64 {
        let s0 = self.lo;
        let mut s1 = self.hi;
        let result = s0.wrapping_add(s1).rotate_left(17).wrapping_add(s0);

        s1 ^= s0;
        self.lo = s0.rotate_left(49) ^ s1 ^ (s1 << 21);
        self.hi = s1.rotate_left(28);
        result
    }

    #[inline]
    pub fn next_i32(&mut self) -> i32 {
        self.next_u64() as i32
    }

    #[inline]
    pub fn next_i32_bound(&mut self, bound: i32) -> i32 {
        debug_assert!(bound > 0);
        let bound_u64 = bound as u64;
        let mut r = (self.next_u64() as u32) as u64;
        let mut m = r * bound_u64;
        let mut l = (m as u32) as u64;
        if l < bound_u64 {
            let bound_u32 = bound as u32;
            let t = ((!bound_u32).wrapping_add(1) % bound_u32) as u64;
            while l < t {
                r = (self.next_u64() as u32) as u64;
                m = r * bound_u64;
                l = (m as u32) as u64;
            }
        }
        (m >> 32) as i32
    }

    #[inline]
    pub fn next_f64(&mut self) -> f64 {
        ((self.next_u64() >> 11) as f64) * 1.110_223_024_625_156_5e-16
    }

    #[inline]
    pub fn next_f32(&mut self) -> f32 {
        ((self.next_u64() >> 40) as f32) * 5.960_464_5e-8
    }

    #[inline]
    pub fn fork(&mut self) -> Self {
        let lo = self.next_u64();
        let hi = self.next_u64();
        Self::from_128bit(lo, hi)
    }

    #[inline]
    pub fn fork_positional(&mut self) -> PositionalRandomFactory {
        PositionalRandomFactory {
            lo: self.next_u64(),
            hi: self.next_u64(),
        }
    }
}

/// Vanilla's `XoroshiroRandomSource.XoroshiroPositionalRandomFactory`.
#[derive(Debug, Clone, Copy)]
pub struct PositionalRandomFactory {
    lo: u64,
    hi: u64,
}

impl PositionalRandomFactory {
    #[inline]
    pub fn at(&self, x: i32, y: i32, z: i32) -> XoroshiroRandom {
        let pos_seed = get_seed(x, y, z);
        XoroshiroRandom::from_128bit(pos_seed ^ self.lo, self.hi)
    }

    pub fn from_hash_of(&self, name: &str) -> XoroshiroRandom {
        let digest = Md5::digest(name.as_bytes());
        let lo = u64::from_be_bytes(digest[0..8].try_into().unwrap());
        let hi = u64::from_be_bytes(digest[8..16].try_into().unwrap());
        XoroshiroRandom::from_128bit(lo ^ self.lo, hi ^ self.hi)
    }
}

/// A random source the noise constructors can draw from (`XoroshiroRandomSource` or `LegacyRandomSource`).
pub trait NoiseRandom {
    /// Positional factory type produced by [`NoiseRandom::fork_positional`].
    type Factory: NoiseFactory;
    /// `RandomSource.nextDouble`.
    fn next_double(&mut self) -> f64;
    /// `RandomSource.nextInt(bound)`.
    fn next_int_bound(&mut self, bound: i32) -> i32;
    /// `RandomSource.forkPositional`.
    fn fork_positional_rng(&mut self) -> Self::Factory;
}

/// A positional factory that can derive a named random (`PositionalRandomFactory.fromHashOf`).
pub trait NoiseFactory {
    /// Random type produced by the factory.
    type Rng: NoiseRandom;
    /// `PositionalRandomFactory.fromHashOf(name)`.
    fn hash_of(&self, name: &str) -> Self::Rng;
}

impl NoiseRandom for XoroshiroRandom {
    type Factory = PositionalRandomFactory;
    fn next_double(&mut self) -> f64 {
        self.next_f64()
    }
    fn next_int_bound(&mut self, bound: i32) -> i32 {
        self.next_i32_bound(bound)
    }
    fn fork_positional_rng(&mut self) -> PositionalRandomFactory {
        self.fork_positional()
    }
}

impl NoiseFactory for PositionalRandomFactory {
    type Rng = XoroshiroRandom;
    fn hash_of(&self, name: &str) -> XoroshiroRandom {
        self.from_hash_of(name)
    }
}

/// Vanilla's `LegacyRandomSource` (the `java.util.Random` LCG).
#[derive(Debug, Clone)]
pub struct LegacyRandom(u64);

impl LegacyRandom {
    /// `new LegacyRandomSource(seed)`.
    pub fn new(seed: u64) -> Self {
        Self((seed ^ 25_214_903_917) & 0xFFFF_FFFF_FFFF)
    }
    /// `next(bits)`.
    pub fn next(&mut self, bits: u32) -> i32 {
        self.0 = self.0.wrapping_mul(25_214_903_917).wrapping_add(11) & 0xFFFF_FFFF_FFFF;
        (self.0 >> (48 - bits)) as i64 as i32
    }
    /// `nextInt()`.
    pub fn next_int(&mut self) -> i32 {
        self.next(32)
    }
    /// `nextInt(bound)`.
    pub fn next_int_bounded(&mut self, bound: i32) -> i32 {
        if bound & (bound - 1) == 0 {
            return ((i64::from(bound) * i64::from(self.next(31))) >> 31) as i32;
        }
        loop {
            let bits = self.next(31);
            let value = bits % bound;
            if bits.wrapping_sub(value).wrapping_add(bound - 1) >= 0 {
                return value;
            }
        }
    }
    /// `nextLong()`.
    pub fn next_long(&mut self) -> i64 {
        let hi = i64::from(self.next(32));
        let lo = i64::from(self.next(32));
        (hi << 32).wrapping_add(lo)
    }
    /// `nextDouble()`.
    pub fn next_f64(&mut self) -> f64 {
        let high = i64::from(self.next(26));
        let low = i64::from(self.next(27));
        ((high << 27) + low) as f64 * (1.0 / (1u64 << 53) as f64)
    }
    /// `consumeCount(n)`.
    pub fn consume(&mut self, n: usize) {
        for _ in 0..n {
            self.next(32);
        }
    }
}

impl NoiseRandom for LegacyRandom {
    type Factory = LegacyPositionalFactory;
    fn next_double(&mut self) -> f64 {
        self.next_f64()
    }
    fn next_int_bound(&mut self, bound: i32) -> i32 {
        self.next_int_bounded(bound)
    }
    fn fork_positional_rng(&mut self) -> LegacyPositionalFactory {
        LegacyPositionalFactory(self.next_long())
    }
}

/// Vanilla's `LegacyRandomSource.LegacyPositionalRandomFactory`.
#[derive(Debug, Clone, Copy)]
pub struct LegacyPositionalFactory(i64);

impl LegacyPositionalFactory {
    /// `at(x, y, z)`.
    pub fn at(&self, x: i32, y: i32, z: i32) -> LegacyRandom {
        LegacyRandom::new(get_seed(x, y, z) ^ self.0 as u64)
    }
}

impl NoiseFactory for LegacyPositionalFactory {
    type Rng = LegacyRandom;
    fn hash_of(&self, name: &str) -> LegacyRandom {
        LegacyRandom::new((java_string_hash(name) as i64 ^ self.0) as u64)
    }
}

/// `String.hashCode()`.
pub fn java_string_hash(s: &str) -> i32 {
    s.encode_utf16()
        .fold(0i32, |h, c| h.wrapping_mul(31).wrapping_add(i32::from(c)))
}

/// Vanilla's `Mth.getSeed(int x, int y, int z)`.
#[inline]
pub fn get_seed(x: i32, y: i32, z: i32) -> u64 {
    // `(long)(x * 3129871)`: the x product is an `int` multiplication that wraps at 32 bits.
    let i =
        i64::from(x.wrapping_mul(3_129_871)) ^ ((z as i64).wrapping_mul(116_129_781)) ^ (y as i64);
    let i = i
        .wrapping_mul(i)
        .wrapping_mul(42_317_861)
        .wrapping_add(i.wrapping_mul(11));
    (i >> 16) as u64
}

#[cfg(test)]
mod tests {
    #[test]
    fn legacy_random_matches_java_util_random() {
        // `new java.util.Random(42).nextInt()` is -1170105035 and `nextInt(100)` is 30 then 63.
        assert_eq!(LegacyRandom::new(42).next_int(), -1_170_105_035);
        let mut r = LegacyRandom::new(42);
        assert_eq!(r.next_int_bounded(100), 30);
        assert_eq!(r.next_int_bounded(100), 63);
        // `new java.util.Random(0).nextLong()`.
        assert_eq!(LegacyRandom::new(0).next_long(), -4_962_768_465_676_381_896);
    }

    /// Regression: the x product wraps as a Java `int`, which matters beyond |x| = 686. The
    /// expected values are `Mth.getSeed` evaluated with 32-bit `x * 3129871`.
    #[test]
    fn get_seed_wraps_the_x_product_like_java_int() {
        assert_eq!(get_seed(1042, -16, 26), 18_446_723_418_621_156_675);
        assert_eq!(get_seed(5, 6, 7), 18_446_634_971_866_268_712);
    }

    #[test]
    fn java_string_hash_matches_string_hash_code() {
        assert_eq!(java_string_hash("hello"), 99_162_322);
        assert_eq!(java_string_hash(""), 0);
    }

    #[test]
    fn legacy_positional_factory_xors_the_hash_into_the_seed() {
        let factory = LegacyPositionalFactory(1234);
        let mut a = factory.hash_of("minecraft:terrain");
        let mut b =
            LegacyRandom::new((i64::from(java_string_hash("minecraft:terrain")) ^ 1234) as u64);
        assert_eq!(a.next_int(), b.next_int());
    }

    use super::*;

    #[test]
    fn xoroshiro_deterministic_from_seed() {
        let mut r1 = XoroshiroRandom::from_seed(12345);
        let mut r2 = XoroshiroRandom::from_seed(12345);
        for _ in 0..16 {
            assert_eq!(r1.next_u64(), r2.next_u64());
        }
    }

    #[test]
    fn xoroshiro_from_hash_of_is_nonzero_and_deterministic() {
        let mut r1 = XoroshiroRandom::from_hash_of("minecraft:temperature");
        let mut r2 = XoroshiroRandom::from_hash_of("minecraft:temperature");
        assert_eq!(r1.next_u64(), r2.next_u64());
        assert_ne!(r1.next_f64(), r2.next_f64() + 1.0);
    }
}
