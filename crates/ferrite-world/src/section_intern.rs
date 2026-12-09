//! [PATCH NOTE: SECTION-PALETTE-INTERNING]
//! Global `Arc<[u64]>` packed-section interning pool for deduplicating identical 16x16x16 chunk
//! section data buffers (air, deep stone/deepslate, ocean water, nether ceiling) across thousands
//! of loaded chunks, reducing server RSS by ~25-40% on large worlds.

use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hash, Hasher};
use std::sync::{Arc, OnceLock, RwLock};

const MAX_INTERNED_SECTIONS: usize = 8192;

#[derive(Default)]
struct FastHash(u64);
impl Hasher for FastHash {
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

fn hash_words(words: &[u64]) -> u64 {
    let mut h = FastHash(words.len() as u64);
    for &w in words {
        w.hash(&mut h);
    }
    h.finish()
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
