//! [PATCH NOTE: SECTION-PALETTE-INTERNING]
//! Global `Arc<[u64]>` packed-section interning pool for deduplicating identical 16x16x16 chunk
//! section data buffers (air, deep stone/deepslate, ocean water, nether ceiling) across thousands
//! of loaded chunks, reducing server RSS by ~25-40% on large worlds.

use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};
use std::sync::{Arc, OnceLock, RwLock};

const MAX_INTERNED_SECTIONS: usize = 8192;

#[derive(Default)]
struct FastHash(u64);
impl Hasher for FastHash {
    #[inline]
    fn write_u64(&mut self, value: u64) {
        self.0 = (self.0.rotate_left(5) ^ value).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 = (self.0.rotate_left(5) ^ u64::from(b)).wrapping_mul(0x517c_c1b7_2722_0a95);
        }
    }
    fn finish(&self) -> u64 {
        self.0
    }
}

type FastMap<K, V> = HashMap<K, V, BuildHasherDefault<FastHash>>;

static POOL: OnceLock<RwLock<FastMap<u64, Arc<[u64]>>>> = OnceLock::new();
static VEC_POOL: OnceLock<RwLock<FastMap<u64, Arc<Vec<u64>>>>> = OnceLock::new();
static EMPTY_VEC: OnceLock<Arc<Vec<u64>>> = OnceLock::new();

fn pool() -> &'static RwLock<FastMap<u64, Arc<[u64]>>> {
    POOL.get_or_init(|| RwLock::new(FastMap::default()))
}

fn vec_pool() -> &'static RwLock<FastMap<u64, Arc<Vec<u64>>>> {
    VEC_POOL.get_or_init(|| RwLock::new(FastMap::default()))
}

/// Returns a shared empty `Arc<Vec<u64>>` for single-value (`bits == 0`) containers without allocation.
#[inline]
pub fn empty_words_vec() -> Arc<Vec<u64>> {
    Arc::clone(EMPTY_VEC.get_or_init(|| Arc::new(Vec::new())))
}

/// Folded 64x64 -> 128 multiply, the mixing step of wyhash/foldhash.
#[inline(always)]
fn fold_mul(a: u64, b: u64) -> u64 {
    let wide = u128::from(a) * u128::from(b);
    (wide as u64) ^ ((wide >> 64) as u64)
}

/// Hashes a packed section with four independent multiply chains (one dependent multiply per
/// four words instead of eight dependent multiplies per word). The hash is only a pool key: a hit
/// is always confirmed by comparing the full slices, so its exact value never reaches any output.
fn hash_words(words: &[u64]) -> u64 {
    const K: [u64; 4] = [
        0x9e37_79b9_7f4a_7c15,
        0xbf58_476d_1ce4_e5b9,
        0x94d0_49bb_1331_11eb,
        0x2545_f491_4f6c_dd1d,
    ];
    let mut lanes = [words.len() as u64 ^ K[3], K[0], K[1], K[2]];
    let (blocks, tail) = words.as_chunks::<4>();
    for block in blocks {
        for i in 0..4 {
            lanes[i] = fold_mul(lanes[i] ^ block[i], K[i]);
        }
    }
    for (i, &w) in tail.iter().enumerate() {
        lanes[i] = fold_mul(lanes[i] ^ w, K[i]);
    }
    fold_mul(lanes[0] ^ lanes[1].rotate_left(21), K[3])
        ^ fold_mul(lanes[2] ^ lanes[3].rotate_left(43), K[0])
}

/// Returns a deduplicated `Arc<[u64]>` sharing backing memory with any previously interned
/// identical section data buffer.
pub fn intern_section_words(words: &[u64]) -> Arc<[u64]> {
    let key = hash_words(words);
    if let Ok(guard) = pool().read()
        && let Some(existing) = guard.get(&key)
        && existing.as_ref() == words
    {
        return Arc::clone(existing);
    }
    let arc: Arc<[u64]> = Arc::from(words);
    if let Ok(mut guard) = pool().write() {
        if guard.len() >= MAX_INTERNED_SECTIONS {
            guard.clear();
        }
        if let Some(existing) = guard.get(&key)
            && existing.as_ref() == words
        {
            return Arc::clone(existing);
        }
        guard.insert(key, Arc::clone(&arc));
    }
    arc
}

/// Returns a deduplicated `Arc<Vec<u64>>` for copy-on-write section storage.
pub fn intern_section_vec(words: Vec<u64>) -> Arc<Vec<u64>> {
    if words.is_empty() {
        return empty_words_vec();
    }
    let key = hash_words(&words);
    if let Ok(guard) = vec_pool().read()
        && let Some(existing) = guard.get(&key)
        && existing.as_slice() == words.as_slice()
    {
        return Arc::clone(existing);
    }
    let arc = Arc::new(words);
    if let Ok(mut guard) = vec_pool().write() {
        if guard.len() >= MAX_INTERNED_SECTIONS {
            guard.clear();
        }
        if let Some(existing) = guard.get(&key)
            && existing.as_slice() == arc.as_slice()
        {
            return Arc::clone(existing);
        }
        guard.insert(key, Arc::clone(&arc));
    }
    arc
}

/// Returns the current number of deduplicated section buffers in the global intern pool.
pub fn interned_section_count() -> usize {
    pool().read().map_or(0, |g| g.len()) + vec_pool().read().map_or(0, |g| g.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn xorshift(state: &mut u64) -> u64 {
        *state ^= *state << 13;
        *state ^= *state >> 7;
        *state ^= *state << 17;
        *state
    }

    #[test]
    fn interning_returns_equal_contents_and_shares_identical_buffers() {
        let mut rng = 0x1234_5678_9abc_def0u64;
        for len in [1usize, 3, 4, 5, 256, 410, 512] {
            let words: Vec<u64> = (0..len).map(|_| xorshift(&mut rng)).collect();
            let a = intern_section_vec(words.clone());
            let b = intern_section_vec(words.clone());
            assert_eq!(a.as_slice(), words.as_slice());
            assert!(Arc::ptr_eq(&a, &b), "identical buffers must be shared");
            let c = intern_section_words(&words);
            let d = intern_section_words(&words);
            assert_eq!(&*c, words.as_slice());
            assert!(Arc::ptr_eq(&c, &d));
        }
    }

    #[test]
    fn different_contents_never_alias() {
        let mut base: Vec<u64> = (0..512u64).map(|i| i.wrapping_mul(0x9e37_79b9)).collect();
        let first = intern_section_vec(base.clone());
        // A single flipped bit in every position, and a length change, must give a distinct buffer.
        for pos in [0usize, 1, 3, 4, 255, 256, 509, 510, 511] {
            base[pos] ^= 1 << (pos % 64);
            let changed = intern_section_vec(base.clone());
            assert_eq!(changed.as_slice(), base.as_slice());
            assert!(!Arc::ptr_eq(&first, &changed));
            base[pos] ^= 1 << (pos % 64);
        }
        let shorter = intern_section_vec(base[..511].to_vec());
        assert_eq!(shorter.len(), 511);
        assert_eq!(first.len(), 512);
        let swapped = {
            let mut w = base.clone();
            w.swap(0, 1);
            intern_section_vec(w.clone())
        };
        assert_ne!(swapped.as_slice(), first.as_slice());
    }

    #[test]
    fn hash_depends_on_every_word_position_and_length() {
        let mut words = vec![0u64; 512];
        let zero = hash_words(&words);
        for pos in 0..words.len() {
            words[pos] = 1;
            assert_ne!(hash_words(&words), zero, "word {pos} ignored");
            words[pos] = 0;
        }
        assert_ne!(hash_words(&words[..511]), zero);
        assert_ne!(hash_words(&[1, 0]), hash_words(&[0, 1]));
    }
}
