//! [PATCH NOTE: SPATIAL-BUCKET-4X4]
//! O(1)-amortized 4x4-block spatial hash grid for item merging and crowded entity collision
//! queries inside a region tick, turning O(N^2) mob-farm / item-flood loops into O(N).

use super::fx::FxMap;

/// Reusable 4x4-block spatial bucket index keyed by `(bx >> 2, bz >> 2)`.
#[derive(Default)]
pub struct SpatialBucket4x4 {
    buckets: FxMap<(i32, i32), Vec<usize>>,
    pool: Vec<Vec<usize>>,
}

impl SpatialBucket4x4 {
    /// Clears all buckets while preserving inner `Vec` capacities across ticks.
    pub fn clear(&mut self) {
        for (_, mut v) in self.buckets.drain() {
            v.clear();
            if self.pool.len() < 512 {
                self.pool.push(v);
            }
        }
    }

    /// Inserts entity slot `idx` at world coordinates `(x, z)`.
    #[inline]
    pub fn insert(&mut self, idx: usize, x: f64, z: f64) {
        let key = ((x.floor() as i32) >> 2, (z.floor() as i32) >> 2);
        let pool = &mut self.pool;
        self.buckets
            .entry(key)
            .or_insert_with(|| pool.pop().unwrap_or_else(|| Vec::with_capacity(8)))
            .push(idx);
    }

    /// Visits every entity slot in the 3x3 neighborhood of 4x4 cells around `(x, z)`
    /// (covering at least +-4 blocks in X and Z).
    #[inline]
    pub fn for_each_nearby(&self, x: f64, z: f64, mut f: impl FnMut(usize)) {
        let cx = (x.floor() as i32) >> 2;
        let cz = (z.floor() as i32) >> 2;
        for dx in -1..=1 {
            for dz in -1..=1 {
                if let Some(list) = self.buckets.get(&(cx + dx, cz + dz)) {
                    for &idx in list {
                        f(idx);
                    }
                }
            }
        }
    }
}
