//! Host-side bridge connecting `ferrite-server` worldgen (`RustGenerator` / `/ferrite pregen`)
//! to the optional `ferrite-gpu-worldgen` native C-ABI plugin (v0.3.0: Overworld/Nether/End).
//!
//! [PATCH NOTE: GPU-WORLDGEN-BRIDGE]
//! When `ferrite_gpu_worldgen.{dll,so,dylib}` is present in `plugins/native/`, `DynamicPluginHooks`
//! automatically registers its `DynamicPluginManager` here at startup. `RustGenerator` dispatches
//! aligned 8x8 chunk tiles (64 chunks per GPU compute pass) for Overworld (0), Nether (1), and
//! End (2), with zero-overhead CPU fallback when no GPU plugin or adapter is available.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use ferrite_dynamic_plugins::{DynamicPluginManager, GpuChunkCoord};
use parking_lot::RwLock;

use super::fx::FxMap;

const MAX_CACHED_GPU_CHUNKS: usize = 2048;
const AUTO_TILE_SIZE: i32 = 8;

static PLUGIN_MANAGER: RwLock<Option<Arc<DynamicPluginManager>>> = RwLock::new(None);
static GPU_CHUNKS_GENERATED: AtomicU64 = AtomicU64::new(0);
static GPU_DISPATCHES: AtomicU64 = AtomicU64::new(0);

/// Registers (or updates) the server's `DynamicPluginManager` so worldgen can dispatch GPU batches.
pub fn register_plugin_manager(manager: Arc<DynamicPluginManager>) {
    *PLUGIN_MANAGER.write() = Some(manager);
}

/// Returns `true` when a GPU worldgen native plugin is loaded and exports the batch symbol.
#[inline]
pub fn is_available() -> bool {
    PLUGIN_MANAGER
        .read()
        .as_ref()
        .is_some_and(|mgr| mgr.has_gpu_worldgen())
}

/// Returns `(total_gpu_chunks_generated, total_gpu_dispatches)` for Prometheus `/metrics` & UI.
pub fn telemetry_counters() -> (u64, u64) {
    (
        GPU_CHUNKS_GENERATED.load(Ordering::Relaxed),
        GPU_DISPATCHES.load(Ordering::Relaxed),
    )
}

/// Thread-safe batch prefetch cache for multi-dimension GPU-accelerated worldgen & `/ferrite pregen`.
#[derive(Default)]
pub struct GpuBatchPrefetcher {
    cache: RwLock<FxMap<(u64, u32, i32, i32), Arc<[f32]>>>,
}

impl GpuBatchPrefetcher {
    #[allow(clippy::too_many_arguments)]
    pub fn prefetch_batch(
        &self,
        seed: u64,
        dimension: u32,
        coords: &[(i32, i32)],
        min_y: i32,
        cell_w: u32,
        cell_h: u32,
        cells_y: u32,
        sea_level: i32,
    ) -> usize {
        let mgr = {
            let guard = PLUGIN_MANAGER.read();
            let Some(m) = guard.as_ref() else {
                return 0;
            };
            Arc::clone(m)
        };
        if !mgr.has_gpu_worldgen() || coords.is_empty() {
            return 0;
        }
        let missing: Vec<GpuChunkCoord> = {
            let guard = self.cache.read();
            coords
                .iter()
                .copied()
                .filter(|&(cx, cz)| !guard.contains_key(&(seed, dimension, cx, cz)))
                .map(|(cx, cz)| GpuChunkCoord { cx, cz })
                .collect()
        };
        if missing.is_empty() {
            return 0;
        }
        let Some((densities, _classes)) = mgr.gpu_generate_density_batch(
            seed,
            dimension,
            &missing,
            min_y,
            cell_w,
            cell_h,
            cells_y,
            sea_level,
        ) else {
            return 0;
        };
        GPU_DISPATCHES.fetch_add(1, Ordering::Relaxed);
        GPU_CHUNKS_GENERATED.fetch_add(missing.len() as u64, Ordering::Relaxed);
        let cells_x = (16 / cell_w.max(1) + 1) as usize;
        let cells_per_chunk = cells_x * (cells_y as usize) * cells_x;
        let mut guard = self.cache.write();
        if guard.len() + missing.len() > MAX_CACHED_GPU_CHUNKS {
            guard.clear();
        }
        for (idx, coord) in missing.iter().enumerate() {
            let start = idx * cells_per_chunk;
            let end = start + cells_per_chunk;
            if end <= densities.len() {
                guard.insert(
                    (seed, dimension, coord.cx, coord.cz),
                    Arc::from(&densities[start..end]),
                );
            }
        }
        missing.len()
    }

    #[allow(clippy::too_many_arguments)]
    pub fn take_or_prefetch_tile(
        &self,
        seed: u64,
        dimension: u32,
        cx: i32,
        cz: i32,
        min_y: i32,
        cell_w: u32,
        cell_h: u32,
        cells_y: u32,
        sea_level: i32,
    ) -> Option<Arc<[f32]>> {
        if let Some(hit) = self.cache.write().remove(&(seed, dimension, cx, cz)) {
            return Some(hit);
        }
        if !is_available() {
            return None;
        }
        let tile_x = cx.div_euclid(AUTO_TILE_SIZE) * AUTO_TILE_SIZE;
        let tile_z = cz.div_euclid(AUTO_TILE_SIZE) * AUTO_TILE_SIZE;
        let mut tile_coords = Vec::with_capacity((AUTO_TILE_SIZE * AUTO_TILE_SIZE) as usize);
        for dz in 0..AUTO_TILE_SIZE {
            for dx in 0..AUTO_TILE_SIZE {
                tile_coords.push((tile_x + dx, tile_z + dz));
            }
        }
        if self.prefetch_batch(
            seed,
            dimension,
            &tile_coords,
            min_y,
            cell_w,
            cell_h,
            cells_y,
            sea_level,
        ) == 0
        {
            return None;
        }
        self.cache.write().remove(&(seed, dimension, cx, cz))
    }

    pub fn take(&self, seed: u64, dimension: u32, cx: i32, cz: i32) -> Option<Arc<[f32]>> {
        self.cache.write().remove(&(seed, dimension, cx, cz))
    }
}
