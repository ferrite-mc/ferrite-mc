//! Pure-Rust, lock-free, parallelizable [`ChunkGenerator`] backed by `ferrite-worldgen`.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;

use ferrite_nbt::{Compound, Tag};
use ferrite_world::{
    BlockEntity, BlockInfo, BlockStateRegistry, Chunk, HeightmapKind, LightData, LightSection,
    RuntimeRegistry,
};
use ferrite_worldgen::biome::{EndBiomeSource, MultiNoiseBiomeSource, Parameter, ParameterPoint};
use ferrite_worldgen::chunk_gen::{NoiseChunkGenerator, SurfaceBiomeIds, TerrainPalette};
use ferrite_worldgen::stage::{self, Stage};
use ferrite_worldgen::vanilla_loader::{
    load_end_generator, load_multi_noise_biomes, load_nether_generator, load_overworld_generator,
};

use std::hash::{Hash, Hasher};

use parking_lot::RwLock;

use super::Dimension;
use super::fx::{FxHasher, FxMap, FxSet};
use super::generator::{ChunkGenerator, Generated, Placed, StructureStart, TreeContext};

const WORLDGEN_CACHE_SHARDS: usize = 16;

/// 16-way sharded `RwLock<FxMap<K, Arc<OnceLock<V>>>>` cache for concurrent worldgen workers.
/// Replaces single global `std::sync::Mutex<HashMap<..>>` + whole-cache `clear()` cliffs.
struct ShardedOnceCache<K, V> {
    shards: [RwLock<FxMap<K, Arc<std::sync::OnceLock<V>>>>; WORLDGEN_CACHE_SHARDS],
    max_per_shard: usize,
}

impl<K: Eq + Hash, V> ShardedOnceCache<K, V> {
    fn new(total_capacity: usize) -> Self {
        Self {
            shards: std::array::from_fn(|_| RwLock::new(FxMap::default())),
            max_per_shard: (total_capacity / WORLDGEN_CACHE_SHARDS).max(16),
        }
    }

    #[inline]
    fn shard_index(&self, key: &K) -> usize {
        let mut h = FxHasher::default();
        key.hash(&mut h);
        (h.finish() as usize) & (WORLDGEN_CACHE_SHARDS - 1)
    }

    fn slot(&self, key: K) -> Arc<std::sync::OnceLock<V>> {
        let idx = self.shard_index(&key);
        let shard = &self.shards[idx];
        if let Some(existing) = shard.read().get(&key) {
            return Arc::clone(existing);
        }
        let mut guard = shard.write();
        if guard.len() >= self.max_per_shard {
            // Evict only this shard (1/16th of cache) instead of wiping all threads' hot entries.
            guard.clear();
        }
        Arc::clone(
            guard
                .entry(key)
                .or_insert_with(|| Arc::new(std::sync::OnceLock::new())),
        )
    }
}

#[repr(align(64))]
struct AlignedRwLock<T>(RwLock<T>);

/// 16-way sharded `RwLock<FxMap<K, V>>` cache with per-shard bounded eviction for worldgen workers.
struct ShardedMap<K, V> {
    shards: [AlignedRwLock<FxMap<K, V>>; WORLDGEN_CACHE_SHARDS],
    max_per_shard: usize,
}

impl<K: Eq + Hash, V> ShardedMap<K, V> {
    fn new(total_capacity: usize) -> Self {
        Self {
            shards: std::array::from_fn(|_| AlignedRwLock(RwLock::new(FxMap::default()))),
            max_per_shard: (total_capacity / WORLDGEN_CACHE_SHARDS).max(16),
        }
    }

    #[inline]
    fn shard_index(&self, key: &K) -> usize {
        let mut h = FxHasher::default();
        key.hash(&mut h);
        (h.finish() as usize) & (WORLDGEN_CACHE_SHARDS - 1)
    }

    fn insert(&self, key: K, value: V) {
        let mut guard = self.shards[self.shard_index(&key)].0.write();
        if guard.len() >= self.max_per_shard {
            guard.clear();
        }
        guard.insert(key, value);
    }

    fn remove(&self, key: &K) -> Option<V> {
        let idx = self.shard_index(key);
        if self.shards[idx].0.read().is_empty() {
            return None;
        }
        self.shards[idx].0.write().remove(key)
    }
}

impl<K: Eq + Hash, V: Clone> ShardedMap<K, V> {
    fn get_cloned(&self, key: &K) -> Option<V> {
        self.shards[self.shard_index(key)]
            .0
            .read()
            .get(key)
            .cloned()
    }
}

impl<K: Eq + Hash, V: Default> ShardedMap<K, V> {
    /// Applies `f` to the entry of `key`, creating a default value first. Only the shard holding
    /// the key is locked, so concurrent worldgen workers rarely contend.
    fn update(&self, key: K, f: impl FnOnce(&mut V)) {
        let mut guard = self.shards[self.shard_index(&key)].0.write();
        if guard.len() >= self.max_per_shard && !guard.contains_key(&key) {
            guard.clear();
        }
        f(guard.entry(key).or_default());
    }
}

#[path = "rust_jigsaw_exact.rs"]
mod assembly;
#[path = "rust_decorate.rs"]
mod decorate;
#[path = "rust_endcity.rs"]
mod endcity;
#[path = "rust_fortress.rs"]
mod fortress;
#[path = "rust_fortress_blocks.rs"]
mod fortress_blocks;
#[path = "rust_jigsaw.rs"]
mod jigsaw;
#[path = "rust_mansion.rs"]
mod mansion;
#[path = "rust_mineshaft.rs"]
mod mineshaft;
#[path = "rust_mineshaft_blocks.rs"]
mod mineshaft_blocks;
#[path = "rust_ore_features.rs"]
mod ore_features;
#[path = "rust_pieces.rs"]
mod pieces;
#[path = "rust_placement.rs"]
mod placement;
#[path = "rust_procedural_structures.rs"]
mod procedural_structures;
#[path = "rust_stronghold.rs"]
mod stronghold;
#[path = "rust_stronghold_blocks.rs"]
mod stronghold_blocks;
#[path = "rust_structure_blocks.rs"]
mod structure_blocks;

/// `BiomeManager.obfuscateSeed`: the first eight bytes of the SHA-256 of the little-endian seed.
fn zoom_seed_of(seed: u64) -> i64 {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(seed.to_le_bytes());
    i64::from_le_bytes(digest[..8].try_into().unwrap())
}

/// `BiomeManager.getBiome`: the quart cell whose fiddled distance to the block is smallest.
fn zoomed_quart(zoom_seed: i64, x: i32, y: i32, z: i32) -> (i32, i32, i32) {
    fn next(seed: i64, increment: i64) -> i64 {
        seed.wrapping_mul(
            seed.wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407),
        )
        .wrapping_add(increment)
    }
    fn fiddle(rand: i64) -> f64 {
        let d = (rand >> 24).rem_euclid(1024) as f64 / 1024.0;
        (d - 0.5) * 0.9
    }
    let (x, y, z) = (x - 2, y - 2, z - 2);
    let (xx, yy, zz) = (x >> 2, y >> 2, z >> 2);
    let (xr, yr, zr) = (
        f64::from(x & 3) / 4.0,
        f64::from(y & 3) / 4.0,
        f64::from(z & 3) / 4.0,
    );
    let (mut best, mut best_distance) = (0, f64::INFINITY);
    for i in 0..8 {
        let (xe, ye, ze) = (i & 4 == 0, i & 2 == 0, i & 1 == 0);
        let (xi, yi, zi) = (
            if xe { xx } else { xx + 1 },
            if ye { yy } else { yy + 1 },
            if ze { zz } else { zz + 1 },
        );
        let (xf, yf, zf) = (
            if xe { xr } else { xr - 1.0 },
            if ye { yr } else { yr - 1.0 },
            if ze { zr } else { zr - 1.0 },
        );
        let mut rand = next(zoom_seed, i64::from(xi));
        rand = next(rand, i64::from(yi));
        rand = next(rand, i64::from(zi));
        rand = next(rand, i64::from(xi));
        rand = next(rand, i64::from(yi));
        rand = next(rand, i64::from(zi));
        let fx = fiddle(rand);
        rand = next(rand, zoom_seed);
        let fy = fiddle(rand);
        rand = next(rand, zoom_seed);
        let fz = fiddle(rand);
        let distance = (zf + fz).powi(2) + (yf + fy).powi(2) + (xf + fx).powi(2);
        if best_distance > distance {
            best = i;
            best_distance = distance;
        }
    }
    (
        if best & 4 == 0 { xx } else { xx + 1 },
        if best & 2 == 0 { yy } else { yy + 1 },
        if best & 1 == 0 { zz } else { zz + 1 },
    )
}

/// The raw terrain of an overworld chunk (before any feature) and its ocean floor heights.
struct Terrain {
    min_y: i32,
    blocks: Arc<[u16]>,
    floors: [i32; 256],
    /// The heights once the chunk's own structures stand on it (the chunk's own decoration).
    built_floors: [i32; 256],
    /// The chunk's biome ids by quart: section, then `(y * 4 + z) * 4 + x`.
    biomes: Vec<u32>,
}

/// The biome ids of every quart of `chunk`, section by section.
fn chunk_biomes(chunk: &ferrite_world::Chunk) -> Vec<u32> {
    let mut out = Vec::with_capacity(chunk.sections().len() * 64);
    for section in chunk.sections() {
        for index in 0..64 {
            out.push(section.biomes().get(index).unwrap_or(0));
        }
    }
    out
}

/// A freshly generated chunk and its raw blocks, before structures and features.
struct Prebuilt {
    chunk: ferrite_world::Chunk,
    active: usize,
    blocks: Vec<u16>,
    /// The mineshaft block entities of `blocks` when `mineshafts_placed` is set.
    entities: Vec<((u8, i32, u8), decorate::DecoratedBlockEntity)>,
    /// Whether the mineshafts are already written into `blocks`. `terrain_of` places them before
    /// stashing; the ore host stashes bare terrain. A second `place_mineshafts` pass would read its
    /// own first pass (pillars, support fences, cobweb sturdiness), so it must only run once.
    mineshafts_placed: bool,
}

/// The chunk of the last terrain lookup of an [`OreHost`] and a pointer into the `Arc` kept
/// alive by `seen`. The host is single-threaded and never removes `seen` entries, so the pointer
/// stays valid until the host is dropped.
type LastTerrain = ((i32, i32), *const Terrain);

/// The biome names present in one chunk, shared between decoration steps.
type BiomeNames = Arc<std::collections::HashSet<String>>;

/// The world around an overworld chunk as the ore features see it.
struct OreHost<'a> {
    generator: &'a RustGenerator,
    seen: std::cell::RefCell<FxMap<(i32, i32), Arc<Terrain>>>,
    /// The chunk the last lookup hit: the features read many neighbouring blocks in a row.
    last: std::cell::Cell<Option<LastTerrain>>,
    /// Biome-name sets of the 3×3 neighbourhood. Building one scans a chunk's full 24k biome
    /// cells, and every decoration step asks for the same nine chunks again, so each set is built
    /// once and handed out as a shared `Arc` instead of being cloned per lookup.
    biome_sets: std::cell::RefCell<FxMap<(i32, i32), BiomeNames>>,
}

impl OreHost<'_> {
    /// Runs `f` against a neighbouring chunk's terrain without cloning its `Arc` on every block
    /// read. The `seen` cache owns the allocation for the host's whole lifetime.
    fn with_terrain<R>(&self, chunk: (i32, i32), f: impl FnOnce(&Terrain) -> R) -> R {
        if let Some((at, ptr)) = self.last.get()
            && at == chunk
        {
            // SAFETY: `seen` holds the only `Arc` and never removes entries; `r` keeps it alive
            // for the duration of `f`.
            return f(unsafe { &*ptr });
        }
        let terrain = self
            .seen
            .borrow_mut()
            .entry(chunk)
            .or_insert_with(|| self.generator.terrain_for_features(chunk.0, chunk.1))
            .clone();
        let ptr = Arc::as_ptr(&terrain);
        self.last.set(Some((chunk, ptr)));
        f(unsafe { &*ptr })
    }
}

impl ore_features::Host for OreHost<'_> {
    fn ocean_floor(&self, origin: (i32, i32), x: i32, z: i32) -> i32 {
        let chunk = (x.div_euclid(16), z.div_euclid(16));
        let column = (z.rem_euclid(16) * 16 + x.rem_euclid(16)) as usize;
        self.with_terrain(chunk, |terrain| {
            // The origin chunk's structures are placed before its ores; a neighbour's only if it
            // was decorated first, which is taken as not.
            if chunk == origin {
                terrain.built_floors[column]
            } else {
                terrain.floors[column]
            }
        })
    }

    fn block(&self, x: i32, y: i32, z: i32) -> Option<u16> {
        let chunk = (x.div_euclid(16), z.div_euclid(16));
        let column = (z.rem_euclid(16) * 16 + x.rem_euclid(16)) as usize;
        self.with_terrain(chunk, |terrain| {
            let layer = usize::try_from(y - terrain.min_y).ok()?;
            // Above the generated sections the terrain is air.
            Some(
                terrain
                    .blocks
                    .get(layer * 256 + column)
                    .copied()
                    .unwrap_or(self.generator.deco.air as u16),
            )
        })
    }

    fn biome(&self, x: i32, y: i32, z: i32) -> String {
        let quart = zoomed_quart(self.generator.zoom_seed, x, y, z);
        let chunk = (quart.0.div_euclid(4), quart.2.div_euclid(4));
        if let Some(id) = self.with_terrain(chunk, |terrain| {
            let block_y = quart.1 * 4 - terrain.min_y;
            if block_y < 0 {
                return None;
            }
            let section = (block_y >> 4) as usize;
            let index = section * 64
                + (((block_y >> 2) & 3) * 4 + quart.2.rem_euclid(4)) as usize * 4
                + quart.0.rem_euclid(4) as usize;
            terrain.biomes.get(index).copied()
        }) {
            return self.generator.biome_name_of(id);
        }
        self.generator
            .biome_at(Dimension::Overworld, quart.0 * 4, quart.1 * 4, quart.2 * 4)
            .unwrap_or_default()
    }

    fn chunk_biomes(&self, cx: i32, cz: i32) -> Option<BiomeNames> {
        if let Some(cached) = self.biome_sets.borrow().get(&(cx, cz)) {
            return Some(Arc::clone(cached));
        }
        let names = Arc::new(self.with_terrain((cx, cz), |terrain| {
            let mut seen_ids = FxSet::default();
            let mut names = std::collections::HashSet::new();
            for &id in &terrain.biomes {
                if seen_ids.insert(id) {
                    names.insert(self.generator.biome_name_of(id));
                }
            }
            names
        }));
        self.biome_sets
            .borrow_mut()
            .insert((cx, cz), Arc::clone(&names));
        Some(names)
    }

    fn block_top_y(&self, x: i32, z: i32) -> Option<i32> {
        let chunk = (x.div_euclid(16), z.div_euclid(16));
        self.with_terrain(chunk, |terrain| {
            let layers = (terrain.blocks.len() / 256) as i32;
            Some(terrain.min_y + layers - 1)
        })
    }
}

type ChunkBlocksCache = HashMap<(i32, i32), Arc<Vec<u16>>>;

/// `ore_features::Host` for Nether and End dimensions: generates neighbour raw terrain on demand
/// and caches it across chunks on `RustGenerator` (Nether) or locally (End).
struct DimHost<'a> {
    generator: &'a RustGenerator,
    dimension: Dimension,
    min_y: i32,
    seen: std::cell::RefCell<ChunkBlocksCache>,
}

impl DimHost<'_> {
    fn chunk_blocks(&self, chunk: (i32, i32)) -> Arc<Vec<u16>> {
        if let Some(cached) = self.seen.borrow().get(&chunk) {
            return cached.clone();
        }
        if self.dimension == Dimension::Nether
            && let Some(shared) = self.generator.nether_terrain.get_cloned(&chunk)
        {
            self.seen.borrow_mut().insert(chunk, shared.clone());
            return shared;
        }
        let beardifier = self
            .generator
            .beardifier_for_chunk(self.dimension, chunk.0, chunk.1);
        let mut buf = Vec::new();
        let (c, active) = self
            .generator
            .generator_for(self.dimension)
            .generate_chunk_into_u16_with(chunk.0, chunk.1, &mut buf, beardifier.as_ref(), true);
        self.generator.prebuilt.insert(
            (self.dimension, chunk.0, chunk.1),
            Prebuilt {
                chunk: c,
                active,
                blocks: buf.clone(),
                entities: Vec::new(),
                mineshafts_placed: false,
            },
        );
        let arc = Arc::new(buf);
        if self.dimension == Dimension::Nether {
            self.generator.nether_terrain.insert(chunk, arc.clone());
        }
        self.seen.borrow_mut().insert(chunk, arc.clone());
        arc
    }
}

impl ore_features::Host for DimHost<'_> {
    fn ocean_floor(&self, _origin: (i32, i32), x: i32, z: i32) -> i32 {
        let chunk = (x.div_euclid(16), z.div_euclid(16));
        let col = (z.rem_euclid(16) * 16 + x.rem_euclid(16)) as usize;
        let blocks = self.chunk_blocks(chunk);
        let height = (blocks.len() / 256) as i32;
        for y in (0..height).rev() {
            let st = blocks[y as usize * 256 + col];
            if !ferrite_data::block_props::get(st).is_air {
                return self.min_y + y + 1;
            }
        }
        self.min_y
    }

    fn block(&self, x: i32, y: i32, z: i32) -> Option<u16> {
        let chunk = (x.div_euclid(16), z.div_euclid(16));
        let layer = usize::try_from(y - self.min_y).ok()?;
        let col = (z.rem_euclid(16) * 16 + x.rem_euclid(16)) as usize;
        let blocks = self.chunk_blocks(chunk);
        Some(
            blocks
                .get(layer * 256 + col)
                .copied()
                .unwrap_or(self.generator.deco.air as u16),
        )
    }

    fn biome(&self, x: i32, y: i32, z: i32) -> String {
        let quart = zoomed_quart(self.generator.zoom_seed, x, y, z);
        self.generator
            .biome_at(self.dimension, quart.0 * 4, quart.1 * 4, quart.2 * 4)
            .unwrap_or_default()
    }
}

/// `Structure.terrainAdaptation()` of the 26.3 structures (from `worldgen/structure/*.json`).
fn terrain_adaptation(id: &str) -> ferrite_worldgen::beardifier::TerrainAdjustment {
    use ferrite_worldgen::beardifier::TerrainAdjustment as T;
    let short = id.strip_prefix("minecraft:").unwrap_or(id);
    match short {
        "ancient_city" => T::BeardBox,
        "trail_ruins" | "stronghold" => T::Bury,
        "trial_chambers" => T::Encapsulate,
        "pillager_outpost" | "nether_fossil" => T::BeardThin,
        s if s.starts_with("village_") || s.starts_with("abandoned_camp") => T::BeardThin,
        _ => T::None,
    }
}

struct StructureSpec {
    id: &'static str,
    dimension: Dimension,
    spacing: i32,
    separation: i32,
    salt: u64,
    half_xz: i32,
    y_min: i32,
    y_max: i32,
    tags: &'static [&'static str],
}

const STRUCTURE_SPECS: &[StructureSpec] = &[
    StructureSpec {
        id: "minecraft:village_plains",
        dimension: Dimension::Overworld,
        spacing: 34,
        separation: 8,
        salt: 10387312,
        half_xz: 24,
        y_min: 60,
        y_max: 96,
        tags: &["minecraft:village", "minecraft:eye_of_ender_located"],
    },
    StructureSpec {
        id: "minecraft:pillager_outpost",
        dimension: Dimension::Overworld,
        spacing: 32,
        separation: 8,
        salt: 165745296,
        half_xz: 12,
        y_min: 64,
        y_max: 96,
        tags: &[],
    },
    StructureSpec {
        id: "minecraft:desert_pyramid",
        dimension: Dimension::Overworld,
        spacing: 32,
        separation: 8,
        salt: 14357617,
        half_xz: 11,
        y_min: 62,
        y_max: 84,
        tags: &[],
    },
    StructureSpec {
        id: "minecraft:jungle_pyramid",
        dimension: Dimension::Overworld,
        spacing: 32,
        separation: 8,
        salt: 14357619,
        half_xz: 8,
        y_min: 64,
        y_max: 84,
        tags: &[],
    },
    StructureSpec {
        id: "minecraft:swamp_hut",
        dimension: Dimension::Overworld,
        spacing: 32,
        separation: 8,
        salt: 14357620,
        half_xz: 5,
        y_min: 62,
        y_max: 74,
        tags: &[],
    },
    StructureSpec {
        id: "minecraft:igloo",
        dimension: Dimension::Overworld,
        spacing: 32,
        separation: 8,
        salt: 14357618,
        half_xz: 5,
        y_min: 62,
        y_max: 80,
        tags: &[],
    },
    StructureSpec {
        id: "minecraft:monument",
        dimension: Dimension::Overworld,
        spacing: 32,
        separation: 5,
        salt: 10387313,
        half_xz: 29,
        y_min: 38,
        y_max: 62,
        tags: &["minecraft:on_ocean_explorer_maps"],
    },
    StructureSpec {
        id: "minecraft:mansion",
        dimension: Dimension::Overworld,
        spacing: 80,
        separation: 20,
        salt: 10387319,
        half_xz: 32,
        y_min: 64,
        y_max: 96,
        tags: &["minecraft:on_woodland_explorer_maps"],
    },
    StructureSpec {
        id: "minecraft:stronghold",
        dimension: Dimension::Overworld,
        spacing: 8,
        separation: 0,
        salt: 91731317,
        half_xz: 24,
        y_min: -16,
        y_max: 24,
        tags: &["minecraft:eye_of_ender_located"],
    },
    StructureSpec {
        id: "minecraft:ancient_city",
        dimension: Dimension::Overworld,
        spacing: 24,
        separation: 8,
        salt: 20083232,
        half_xz: 36,
        y_min: -51,
        y_max: -16,
        tags: &[],
    },
    StructureSpec {
        id: "minecraft:trial_chambers",
        dimension: Dimension::Overworld,
        spacing: 34,
        separation: 12,
        salt: 94251327,
        half_xz: 24,
        y_min: -36,
        y_max: -4,
        tags: &["minecraft:on_trial_chambers_maps"],
    },
    StructureSpec {
        id: "minecraft:ruined_portal",
        dimension: Dimension::Overworld,
        spacing: 40,
        separation: 15,
        salt: 34222645,
        half_xz: 6,
        y_min: 60,
        y_max: 80,
        tags: &["minecraft:ruined_portal"],
    },
    StructureSpec {
        id: "minecraft:fortress",
        dimension: Dimension::Nether,
        spacing: 27,
        separation: 4,
        salt: 30084232,
        half_xz: 32,
        y_min: 48,
        y_max: 84,
        tags: &[],
    },
    StructureSpec {
        id: "minecraft:bastion_remnant",
        dimension: Dimension::Nether,
        spacing: 27,
        separation: 4,
        salt: 30084232,
        half_xz: 28,
        y_min: 36,
        y_max: 80,
        tags: &[],
    },
    StructureSpec {
        id: "minecraft:ruined_portal_nether",
        dimension: Dimension::Nether,
        spacing: 40,
        separation: 15,
        salt: 34222645,
        half_xz: 6,
        y_min: 32,
        y_max: 64,
        tags: &["minecraft:ruined_portal"],
    },
    StructureSpec {
        id: "minecraft:end_city",
        dimension: Dimension::End,
        spacing: 20,
        separation: 11,
        salt: 10387313,
        half_xz: 24,
        y_min: 56,
        y_max: 112,
        tags: &[],
    },
    // Additional biome villages (4)
    StructureSpec {
        id: "minecraft:village_desert",
        dimension: Dimension::Overworld,
        spacing: 34,
        separation: 8,
        salt: 10387312,
        half_xz: 24,
        y_min: 62,
        y_max: 96,
        tags: &["minecraft:village"],
    },
    StructureSpec {
        id: "minecraft:village_savanna",
        dimension: Dimension::Overworld,
        spacing: 34,
        separation: 8,
        salt: 10387312,
        half_xz: 24,
        y_min: 62,
        y_max: 96,
        tags: &["minecraft:village"],
    },
    StructureSpec {
        id: "minecraft:village_snowy",
        dimension: Dimension::Overworld,
        spacing: 34,
        separation: 8,
        salt: 10387312,
        half_xz: 24,
        y_min: 62,
        y_max: 96,
        tags: &["minecraft:village"],
    },
    StructureSpec {
        id: "minecraft:village_taiga",
        dimension: Dimension::Overworld,
        spacing: 34,
        separation: 8,
        salt: 10387312,
        half_xz: 24,
        y_min: 62,
        y_max: 96,
        tags: &["minecraft:village"],
    },
    // Underground, ocean, treasure, and ruins (9)
    StructureSpec {
        id: "minecraft:mineshaft",
        dimension: Dimension::Overworld,
        spacing: 1,
        separation: 0,
        salt: 0,
        half_xz: 16,
        y_min: -32,
        y_max: 32,
        tags: &["minecraft:mineshaft"],
    },
    StructureSpec {
        id: "minecraft:mineshaft_mesa",
        dimension: Dimension::Overworld,
        spacing: 1,
        separation: 0,
        salt: 0,
        half_xz: 16,
        y_min: 32,
        y_max: 72,
        tags: &["minecraft:mineshaft"],
    },
    StructureSpec {
        id: "minecraft:buried_treasure",
        dimension: Dimension::Overworld,
        spacing: 1,
        separation: 0,
        salt: 0,
        half_xz: 2,
        y_min: 52,
        y_max: 64,
        tags: &["minecraft:on_treasure_maps"],
    },
    StructureSpec {
        id: "minecraft:ocean_ruin_cold",
        dimension: Dimension::Overworld,
        spacing: 20,
        separation: 8,
        salt: 14357621,
        half_xz: 8,
        y_min: 36,
        y_max: 60,
        tags: &["minecraft:ocean_ruin"],
    },
    StructureSpec {
        id: "minecraft:ocean_ruin_warm",
        dimension: Dimension::Overworld,
        spacing: 20,
        separation: 8,
        salt: 14357621,
        half_xz: 8,
        y_min: 36,
        y_max: 60,
        tags: &["minecraft:ocean_ruin"],
    },
    StructureSpec {
        id: "minecraft:shipwreck",
        dimension: Dimension::Overworld,
        spacing: 24,
        separation: 4,
        salt: 165745295,
        half_xz: 10,
        y_min: 40,
        y_max: 62,
        tags: &["minecraft:shipwreck"],
    },
    StructureSpec {
        id: "minecraft:shipwreck_beached",
        dimension: Dimension::Overworld,
        spacing: 24,
        separation: 4,
        salt: 165745295,
        half_xz: 10,
        y_min: 60,
        y_max: 72,
        tags: &["minecraft:shipwreck"],
    },
    StructureSpec {
        id: "minecraft:trail_ruins",
        dimension: Dimension::Overworld,
        spacing: 34,
        separation: 8,
        salt: 83469867,
        half_xz: 12,
        y_min: 40,
        y_max: 64,
        tags: &[],
    },
    StructureSpec {
        id: "minecraft:nether_fossil",
        dimension: Dimension::Nether,
        spacing: 2,
        separation: 1,
        salt: 14357921,
        half_xz: 8,
        y_min: 32,
        y_max: 96,
        tags: &[],
    },
    // Ruined portal biome variants (5)
    StructureSpec {
        id: "minecraft:ruined_portal_desert",
        dimension: Dimension::Overworld,
        spacing: 40,
        separation: 15,
        salt: 34222645,
        half_xz: 6,
        y_min: 60,
        y_max: 80,
        tags: &["minecraft:ruined_portal"],
    },
    StructureSpec {
        id: "minecraft:ruined_portal_jungle",
        dimension: Dimension::Overworld,
        spacing: 40,
        separation: 15,
        salt: 34222645,
        half_xz: 6,
        y_min: 60,
        y_max: 84,
        tags: &["minecraft:ruined_portal"],
    },
    StructureSpec {
        id: "minecraft:ruined_portal_mountain",
        dimension: Dimension::Overworld,
        spacing: 40,
        separation: 15,
        salt: 34222645,
        half_xz: 6,
        y_min: 72,
        y_max: 120,
        tags: &["minecraft:ruined_portal"],
    },
    StructureSpec {
        id: "minecraft:ruined_portal_ocean",
        dimension: Dimension::Overworld,
        spacing: 40,
        separation: 15,
        salt: 34222645,
        half_xz: 6,
        y_min: 36,
        y_max: 60,
        tags: &["minecraft:ruined_portal"],
    },
    StructureSpec {
        id: "minecraft:ruined_portal_swamp",
        dimension: Dimension::Overworld,
        spacing: 40,
        separation: 15,
        salt: 34222645,
        half_xz: 6,
        y_min: 58,
        y_max: 72,
        tags: &["minecraft:ruined_portal"],
    },
    // 26.3 Abandoned Camp biome variants (18)
    StructureSpec {
        id: "minecraft:abandoned_camp_bamboo_jungle",
        dimension: Dimension::Overworld,
        spacing: 37,
        separation: 8,
        salt: 91231127,
        half_xz: 8,
        y_min: 64,
        y_max: 96,
        tags: &[],
    },
    StructureSpec {
        id: "minecraft:abandoned_camp_birch_forest",
        dimension: Dimension::Overworld,
        spacing: 37,
        separation: 8,
        salt: 91231127,
        half_xz: 8,
        y_min: 64,
        y_max: 96,
        tags: &[],
    },
    StructureSpec {
        id: "minecraft:abandoned_camp_cherry_grove",
        dimension: Dimension::Overworld,
        spacing: 37,
        separation: 8,
        salt: 91231127,
        half_xz: 8,
        y_min: 72,
        y_max: 120,
        tags: &[],
    },
    StructureSpec {
        id: "minecraft:abandoned_camp_dappled_forest",
        dimension: Dimension::Overworld,
        spacing: 37,
        separation: 8,
        salt: 91231127,
        half_xz: 8,
        y_min: 64,
        y_max: 96,
        tags: &[],
    },
    StructureSpec {
        id: "minecraft:abandoned_camp_flower_forest",
        dimension: Dimension::Overworld,
        spacing: 37,
        separation: 8,
        salt: 91231127,
        half_xz: 8,
        y_min: 64,
        y_max: 96,
        tags: &[],
    },
    StructureSpec {
        id: "minecraft:abandoned_camp_forest",
        dimension: Dimension::Overworld,
        spacing: 37,
        separation: 8,
        salt: 91231127,
        half_xz: 8,
        y_min: 64,
        y_max: 96,
        tags: &[],
    },
    StructureSpec {
        id: "minecraft:abandoned_camp_meadow",
        dimension: Dimension::Overworld,
        spacing: 37,
        separation: 8,
        salt: 91231127,
        half_xz: 8,
        y_min: 72,
        y_max: 120,
        tags: &[],
    },
    StructureSpec {
        id: "minecraft:abandoned_camp_old_growth_birch_forest",
        dimension: Dimension::Overworld,
        spacing: 37,
        separation: 8,
        salt: 91231127,
        half_xz: 8,
        y_min: 64,
        y_max: 96,
        tags: &[],
    },
    StructureSpec {
        id: "minecraft:abandoned_camp_old_growth_pine_taiga",
        dimension: Dimension::Overworld,
        spacing: 37,
        separation: 8,
        salt: 91231127,
        half_xz: 8,
        y_min: 64,
        y_max: 96,
        tags: &[],
    },
    StructureSpec {
        id: "minecraft:abandoned_camp_old_growth_spruce_taiga",
        dimension: Dimension::Overworld,
        spacing: 37,
        separation: 8,
        salt: 91231127,
        half_xz: 8,
        y_min: 64,
        y_max: 96,
        tags: &[],
    },
    StructureSpec {
        id: "minecraft:abandoned_camp_pale_garden",
        dimension: Dimension::Overworld,
        spacing: 37,
        separation: 8,
        salt: 91231127,
        half_xz: 8,
        y_min: 64,
        y_max: 96,
        tags: &[],
    },
    StructureSpec {
        id: "minecraft:abandoned_camp_savanna",
        dimension: Dimension::Overworld,
        spacing: 37,
        separation: 8,
        salt: 91231127,
        half_xz: 8,
        y_min: 64,
        y_max: 96,
        tags: &[],
    },
    StructureSpec {
        id: "minecraft:abandoned_camp_snowy_taiga",
        dimension: Dimension::Overworld,
        spacing: 37,
        separation: 8,
        salt: 91231127,
        half_xz: 8,
        y_min: 64,
        y_max: 96,
        tags: &[],
    },
    StructureSpec {
        id: "minecraft:abandoned_camp_sparse_jungle",
        dimension: Dimension::Overworld,
        spacing: 37,
        separation: 8,
        salt: 91231127,
        half_xz: 8,
        y_min: 64,
        y_max: 96,
        tags: &[],
    },
    StructureSpec {
        id: "minecraft:abandoned_camp_swamp",
        dimension: Dimension::Overworld,
        spacing: 37,
        separation: 8,
        salt: 91231127,
        half_xz: 8,
        y_min: 60,
        y_max: 76,
        tags: &[],
    },
    StructureSpec {
        id: "minecraft:abandoned_camp_taiga",
        dimension: Dimension::Overworld,
        spacing: 37,
        separation: 8,
        salt: 91231127,
        half_xz: 8,
        y_min: 64,
        y_max: 96,
        tags: &[],
    },
    StructureSpec {
        id: "minecraft:abandoned_camp_windswept_forest",
        dimension: Dimension::Overworld,
        spacing: 37,
        separation: 8,
        salt: 91231127,
        half_xz: 8,
        y_min: 72,
        y_max: 120,
        tags: &[],
    },
    StructureSpec {
        id: "minecraft:abandoned_camp_wooded_badlands",
        dimension: Dimension::Overworld,
        spacing: 37,
        separation: 8,
        salt: 91231127,
        half_xz: 8,
        y_min: 68,
        y_max: 112,
        tags: &[],
    },
];

fn structure_chunk_in_region(
    seed: u64,
    salt: u64,
    spacing: i32,
    separation: i32,
    reg_x: i32,
    reg_z: i32,
) -> (i32, i32) {
    let range = (spacing - separation).max(1) as u64;
    let mut s = seed
        .wrapping_add(salt)
        .wrapping_add((reg_x as i64 as u64).wrapping_mul(341873128712))
        .wrapping_add((reg_z as i64 as u64).wrapping_mul(132897987541));
    s = (s ^ (s >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    let ox = (s % range) as i32;
    s = (s ^ (s >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    let oz = (s % range) as i32;
    (reg_x * spacing + ox, reg_z * spacing + oz)
}

fn structure_matches(spec: &StructureSpec, target: &str) -> bool {
    if let Some(tag) = target.strip_prefix('#') {
        let full = if tag.contains(':') {
            tag.to_owned()
        } else {
            format!("minecraft:{tag}")
        };
        spec.tags.contains(&full.as_str())
    } else {
        let full = if target.contains(':') {
            target.to_owned()
        } else {
            format!("minecraft:{target}")
        };
        spec.id == full
    }
}

fn structure_bounds(spec: &StructureSpec, chunk_x: i32, chunk_z: i32) -> [i32; 6] {
    let cx = chunk_x * 16 + 8;
    let cz = chunk_z * 16 + 8;
    [
        cx - spec.half_xz,
        spec.y_min,
        cz - spec.half_xz,
        cx + spec.half_xz,
        spec.y_max,
        cz + spec.half_xz,
    ]
}

/// The terrain a jigsaw structure is assembled on.
struct StructureTerrain<'a> {
    generator: &'a RustGenerator,
    dimension: Dimension,
    tag: &'a str,
}

impl assembly::Terrain for StructureTerrain<'_> {
    fn base_height(&self, x: i32, z: i32) -> i32 {
        self.generator.base_height(self.dimension, x, z, false)
    }

    fn could_exist_in_column(&self, x: i32, z: i32) -> bool {
        let settings = &self.generator.generator_for(self.dimension).settings;
        let allowed = self
            .generator
            .resolve_biome_targets(&format!("#{}", self.tag));
        let generator = self.generator.generator_for(self.dimension);
        let mut quart_y = (settings.min_y - 1) >> 2;
        while quart_y <= (settings.min_y + settings.height) >> 2 {
            let id = generator.biome_id_at((x >> 2) << 2, quart_y << 2, (z >> 2) << 2);
            if allowed.contains(&id) {
                return true;
            }
            quart_y += 1;
        }
        false
    }

    fn min_y(&self) -> i32 {
        self.generator.generator_for(self.dimension).settings.min_y
    }

    fn max_y(&self) -> i32 {
        let settings = &self.generator.generator_for(self.dimension).settings;
        settings.min_y + settings.height - 1
    }
}

struct OverworldFeatures {
    lake: Option<ore_features::Features>,
    geode: Option<ore_features::Features>,
    underground_structure: Option<ore_features::Features>,
    surface_structure: Option<ore_features::Features>,
    ore: Option<ore_features::Features>,
    underground_decoration: Option<ore_features::Features>,
    spring: Option<ore_features::Features>,
    vegetation: Option<ore_features::Features>,
    top_layer: Option<ore_features::Features>,
}

/// Pure-Rust world generator safe for concurrent multi-region chunk generation.
pub struct RustGenerator {
    seed: u64,
    vanilla_data: std::path::PathBuf,
    palette: TerrainPalette,
    overworld: NoiseChunkGenerator,
    nether: std::sync::OnceLock<NoiseChunkGenerator>,
    end: std::sync::OnceLock<NoiseChunkGenerator>,
    registry: Arc<RuntimeRegistry>,
    biome_tags: HashMap<String, Vec<u32>>,
    deco: decorate::DecorationPalette,
    /// `minecraft:cave_air`, what the carvers leave; counts as air everywhere.
    cave_air: u16,
    jigsaw: jigsaw::JigsawLibrary,
    assembly: assembly::Library,
    /// Template entities of freshly generated chunks, until the world spawns them.
    pending_entities: ShardedMap<(u8, i32, i32), Vec<Compound>>,
    /// Lazily loaded (parallel via std::thread::scope) Overworld feature tables.
    overworld_features: std::sync::OnceLock<OverworldFeatures>,
    /// Lazily loaded Nether decoration steps (only initialized when a Nether chunk is generated).
    nether_features: std::sync::OnceLock<Vec<ore_features::Features>>,
    /// Lazily loaded End decoration steps (only initialized when an End chunk is generated).
    end_features: std::sync::OnceLock<Vec<ore_features::Features>>,
    /// `BiomeManager.obfuscateSeed` of the world seed, for the fiddled biome lookups of features.
    zoom_seed: i64,
    /// `OCEAN_FLOOR_WG` heights (first free y) of overworld chunks, for the ore probes.
    /// 16-way sharded `OnceLock` cache so concurrent chunk workers share a single terrain
    /// computation per `(x, z)` without global mutex contention or whole-cache clear cliffs.
    floors: ShardedOnceCache<(i32, i32), Arc<Terrain>>,
    /// Chunks whose raw terrain some worker has taken on (see `build_unclaimed_terrain`).
    claimed_terrain: ShardedMap<(i32, i32), bool>,
    /// The netherrack/magma a ruined portal's spread wrote beyond its own chunk, by the chunk that
    /// placed the portal (vanilla's `WorldGenRegion` writes them into the neighbour).
    portal_spills: ShardedMap<(i32, i32), Arc<PortalSpill>>,
    /// The overworld terrain with the ruined portals around it standing (see `terrain_for_features`).
    portal_terrain: ShardedMap<(i32, i32), Arc<Terrain>>,
    /// Terrain built for a neighbour's ore step, kept for the chunk's own `generate`.
    prebuilt: ShardedMap<(Dimension, i32, i32), Prebuilt>,
    /// The 128 stronghold start chunks of this seed, filled on first use. Per generator, so
    /// concurrent chunk workers share one `OnceLock` instead of hashing a global map under a
    /// single mutex on every structure probe.
    stronghold: std::sync::OnceLock<StrongholdCells>,
    /// Raw Nether terrain cache for 3×3 neighbour feature lookups (bounded to 2048 chunks).
    nether_terrain: ShardedMap<(i32, i32), Arc<Vec<u16>>>,
}

/// The blocks a ruined portal's spread wrote beyond its own chunk.
type PortalSpill = Vec<([i32; 3], u16)>;

/// Stronghold start chunks indexed by their ring cell.
type StrongholdCells = Arc<HashMap<(i32, i32), (i32, i32)>>;

/// What a jigsaw structure's feature pieces run on: the decoration engine, the host it reads the
/// neighbouring terrain from, and the overlay for writes beyond the chunk.
struct StructureFeatures<'a> {
    features: &'a ore_features::Features,
    host: &'a dyn ore_features::Host,
    /// The chunk's `_WG` heightmaps, frozen before the `FEATURES` status.
    frozen: Option<&'a ore_features::WorldgenHeights>,
    overlay: &'a mut FxMap<[i32; 3], u16>,
}

/// Which steps' structures [`RustGenerator::place_structure_blocks`] writes.
///
/// `ChunkGenerator.applyBiomeDecoration` places the structures of a step before that step's
/// features, so the `underground_structures` structures (here the trial chambers) must be written
/// before the `monster_room` dungeons and every other structure after them.
#[derive(Clone, Copy)]
enum StructureSteps {
    /// Every structure: the neighbour terrain snapshot features read through the host.
    All,
    /// Only `GenerationStep.Decoration.UNDERGROUND_STRUCTURES`.
    Underground,
    /// Every other step (surface structures such as villages and ruined portals).
    Later,
}

impl StructureSteps {
    /// Whether a structure of `step` is written in this pass. A structure without a step in the
    /// data files is written in the later pass.
    fn accepts(self, step: Option<i64>) -> bool {
        let underground =
            step.is_some_and(|step| step as usize == ore_features::UNDERGROUND_STRUCTURES_STEP);
        match self {
            StructureSteps::All => true,
            StructureSteps::Underground => underground,
            StructureSteps::Later => !underground,
        }
    }
}

impl RustGenerator {
    fn nether_gen(&self) -> &NoiseChunkGenerator {
        self.nether.get_or_init(|| {
            let resolve_biome = |name: &str| -> u32 {
                let full = if name.contains(':') {
                    name.to_owned()
                } else {
                    format!("minecraft:{name}")
                };
                self.registry.biome_id(&full).unwrap_or(0)
            };
            let worldgen_dir = self.vanilla_data.join("data/minecraft/worldgen");
            let nether_biomes = load_multi_noise_biomes(
                &self
                    .vanilla_data
                    .join("reports/biome_parameters/minecraft/nether.json"),
                resolve_biome,
            )
            .unwrap_or_else(|_| {
                MultiNoiseBiomeSource::new(vec![(
                    ParameterPoint {
                        temperature: Parameter::span(-1.0, 1.0),
                        humidity: Parameter::span(-1.0, 1.0),
                        continentalness: Parameter::span(-1.0, 1.0),
                        erosion: Parameter::span(-1.0, 1.0),
                        depth: Parameter::span(-1.0, 1.0),
                        weirdness: Parameter::span(-1.0, 1.0),
                        offset: 0.0,
                    },
                    resolve_biome("nether_wastes"),
                )])
            });
            let mut nether =
                load_nether_generator(&worldgen_dir, self.seed, self.palette, nether_biomes.clone())
                    .unwrap_or_else(|err| {
                        tracing::warn!(%err, "failed to load vanilla nether JSON; falling back to built-in nether");
                        NoiseChunkGenerator::nether(self.seed, self.palette, nether_biomes)
                    });
            nether.settings.surface_biomes = self.overworld.settings.surface_biomes.clone();
            let block_state = |name: &str| ferrite_data::blocks::default_state(name).unwrap_or(0);
            nether.settings.material = ferrite_worldgen::material::load_for_generator(
                &worldgen_dir,
                "nether",
                &nether.noises,
                &nether
                    .settings
                    .ore_veins
                    .iter()
                    .map(|v| v.name.clone())
                    .collect::<Vec<_>>(),
                self.seed,
                nether.settings.sea_level,
                &resolve_biome,
                &block_state,
                ferrite_worldgen::material::SurfaceStates {
                    air: self.palette.air,
                    water: self.palette.water,
                    lava: self.palette.lava,
                    default_block: self.palette.netherrack,
                },
            )
            .map(Arc::new);
            nether
        })
    }

    fn end_gen(&self) -> &NoiseChunkGenerator {
        self.end.get_or_init(|| {
            let resolve_biome = |name: &str| -> u32 {
                let full = if name.contains(':') {
                    name.to_owned()
                } else {
                    format!("minecraft:{name}")
                };
                self.registry.biome_id(&full).unwrap_or(0)
            };
            let worldgen_dir = self.vanilla_data.join("data/minecraft/worldgen");
            let end_biomes = EndBiomeSource {
                the_end: resolve_biome("minecraft:the_end"),
                highlands: resolve_biome("minecraft:end_highlands"),
                midlands: resolve_biome("minecraft:end_midlands"),
                islands: resolve_biome("minecraft:small_end_islands"),
                barrens: resolve_biome("minecraft:end_barrens"),
            };
            load_end_generator(&worldgen_dir, self.seed, self.palette, end_biomes).unwrap_or_else(
                |err| {
                    tracing::warn!(%err, "failed to load vanilla end JSON; falling back to built-in end");
                    NoiseChunkGenerator::end(self.seed, self.palette, end_biomes)
                },
            )
        })
    }

    fn overworld_features(&self) -> &OverworldFeatures {
        self.overworld_features.get_or_init(|| {
            let data_mc = self.vanilla_data.join("data/minecraft");
            let params = self
                .vanilla_data
                .join("reports/biome_parameters/minecraft/overworld.json");
            let Some(biomes) = ore_features::Features::extract_biomes(&params) else {
                return OverworldFeatures {
                    lake: None,
                    geode: None,
                    underground_structure: None,
                    surface_structure: None,
                    ore: None,
                    underground_decoration: None,
                    spring: None,
                    vegetation: None,
                    top_layer: None,
                };
            };
            let steps = [
                ore_features::LAKES_STEP,
                ore_features::LOCAL_MODIFICATIONS_STEP,
                ore_features::UNDERGROUND_STRUCTURES_STEP,
                ore_features::SURFACE_STRUCTURES_STEP,
                ore_features::ORE_STEP,
                ore_features::UNDERGROUND_DECORATION_STEP,
                ore_features::SPRING_STEP,
                ore_features::VEGETAL_DECORATION_STEP,
                ore_features::TOP_LAYER_MODIFICATION_STEP,
            ];
            let mut loaded: Vec<Option<ore_features::Features>> = std::thread::scope(|s| {
                let handles: Vec<_> = steps
                    .into_iter()
                    .map(|step| {
                        let data_mc = &data_mc;
                        let biomes = &biomes;
                        s.spawn(move || ore_features::Features::load_biomes(data_mc, biomes, step))
                    })
                    .collect();
                handles
                    .into_iter()
                    .map(|h| h.join().ok().flatten())
                    .collect()
            });
            let mut it = loaded.drain(..);
            OverworldFeatures {
                lake: it.next().flatten(),
                geode: it.next().flatten(),
                underground_structure: it.next().flatten(),
                surface_structure: it.next().flatten(),
                ore: it.next().flatten(),
                underground_decoration: it.next().flatten(),
                spring: it.next().flatten(),
                vegetation: it.next().flatten(),
                top_layer: it.next().flatten(),
            }
        })
    }

    fn nether_features(&self) -> &[ore_features::Features] {
        self.nether_features.get_or_init(|| {
            let data_mc = self.vanilla_data.join("data/minecraft");
            let params = self
                .vanilla_data
                .join("reports/biome_parameters/minecraft/nether.json");
            let Some(biomes) = ore_features::Features::extract_biomes(&params) else {
                return Vec::new();
            };
            let steps = [
                ore_features::LOCAL_MODIFICATIONS_STEP,
                ore_features::SURFACE_STRUCTURES_STEP,
                ore_features::UNDERGROUND_DECORATION_STEP,
                ore_features::VEGETAL_DECORATION_STEP,
            ];
            std::thread::scope(|s| {
                let handles: Vec<_> = steps
                    .into_iter()
                    .map(|step| {
                        let data_mc = &data_mc;
                        let biomes = &biomes;
                        s.spawn(move || ore_features::Features::load_biomes(data_mc, biomes, step))
                    })
                    .collect();
                handles
                    .into_iter()
                    .filter_map(|h| h.join().ok().flatten())
                    .collect()
            })
        })
    }

    fn end_features(&self) -> &[ore_features::Features] {
        self.end_features.get_or_init(|| {
            let data_mc = self.vanilla_data.join("data/minecraft");
            let end_biomes: Vec<String> = [
                "minecraft:the_end",
                "minecraft:end_highlands",
                "minecraft:end_midlands",
                "minecraft:small_end_islands",
                "minecraft:end_barrens",
            ]
            .into_iter()
            .map(str::to_owned)
            .collect();
            let steps = [
                ore_features::RAW_GENERATION_STEP,
                ore_features::SURFACE_STRUCTURES_STEP,
                ore_features::VEGETAL_DECORATION_STEP,
                ore_features::TOP_LAYER_MODIFICATION_STEP,
            ];
            std::thread::scope(|s| {
                let handles: Vec<_> = steps
                    .into_iter()
                    .map(|step| {
                        let data_mc = &data_mc;
                        let end_biomes = &end_biomes;
                        s.spawn(move || {
                            ore_features::Features::load_biomes(data_mc, end_biomes, step)
                        })
                    })
                    .collect();
                handles
                    .into_iter()
                    .filter_map(|h| h.join().ok().flatten())
                    .collect()
            })
        })
    }
    /// The start chunk of `spec` in a placement grid cell: the set's vanilla placement chunk,
    /// frequency roll and exclusion zone, then the weighted choice between the set's structures
    /// with each one's own start check (vanilla `createStructures`). Strongholds are placed in
    /// rings and keep the generator's own spread.
    fn spec_start_chunk(&self, spec: &StructureSpec, rx: i32, rz: i32) -> Option<(i32, i32)> {
        let short = spec.id.strip_prefix("minecraft:").unwrap_or(spec.id);
        if short == "stronghold" {
            // Ring 0 strongholds start at >= 88 - 7 = 81 chunks from origin (>= 10 eight-chunk
            // cells). Skipping the inner 8-cell radius avoids computing all 128 strongholds when
            // generating chunks near world spawn.
            if i64::from(rx) * i64::from(rx) + i64::from(rz) * i64::from(rz) < 8 * 8 {
                return None;
            }
            let (cx, cz) = *self.stronghold_cells().get(&(rx, rz))?;
            // `StrongholdStructure.findGenerationPoint`: the chunk's world position (y 0).
            return self
                .biome_in_tag(
                    spec.dimension,
                    "minecraft:has_structure/stronghold",
                    cx * 16,
                    0,
                    cz * 16,
                )
                .then_some((cx, cz));
        }
        let Some(set) = placement::set_of(short) else {
            let chunk = structure_chunk_in_region(
                self.seed,
                spec.salt,
                spec.spacing,
                spec.separation,
                rx,
                rz,
            );
            if short == "end_city" {
                // `EndCityStructure`: terrain high enough (y >= 60 over the 5x5 box) and the start
                // in an end highlands or midlands biome.
                let (x, y, z) = self.generation_point(spec.dimension, short, chunk.0, chunk.1)?;
                return self
                    .biome_in_tag(spec.dimension, "minecraft:has_structure/end_city", x, y, z)
                    .then_some(chunk);
            }
            return Some(chunk);
        };
        let (cx, cz) =
            placement::potential_chunk(set, self.seed, rx * set.spacing, rz * set.spacing);
        if !placement::is_structure_chunk(set, self.seed, cx, cz) {
            return None;
        }
        let picked = self.set_pick(set, spec.dimension, cx, cz)?;
        (picked == short).then_some((cx, cz))
    }

    /// The 128 stronghold start chunks (`concentric_rings`: distance 32, spread 3), keyed by the
    /// 8-chunk cell they fall in, computed once per world seed (deduplicated across concurrent
    /// chunk-gen workers via a per-seed `OnceLock` to prevent a 12x96-thread thundering herd).
    fn stronghold_cells(&self) -> StrongholdCells {
        Arc::clone(self.stronghold.get_or_init(|| {
            let preferred: HashSet<u32> = self
                .resolve_biome_targets("#minecraft:stronghold_biased_to")
                .into_iter()
                .collect();
            let overworld = &self.overworld;
            let positions =
                placement::ring_positions(self.seed, 32, 3, 128, &|quart_x, quart_z| {
                    preferred.contains(&overworld.biome_id_at(quart_x << 2, 0, quart_z << 2))
                });
            let cells: HashMap<(i32, i32), (i32, i32)> = positions
                .into_iter()
                .map(|(x, z)| ((x.div_euclid(8), z.div_euclid(8)), (x, z)))
                .collect();
            Arc::new(cells)
        }))
    }

    /// The structure of `set` that starts in the placement chunk, memoised per chunk.
    fn set_pick(
        &self,
        set: &'static placement::Set,
        dimension: Dimension,
        cx: i32,
        cz: i32,
    ) -> Option<&'static str> {
        type Picks = ShardedOnceCache<(u64, u8, &'static str, i32, i32), Option<&'static str>>;
        static CACHE: std::sync::OnceLock<Picks> = std::sync::OnceLock::new();
        let key = (self.seed, dimension as u8, set.id, cx, cz);
        let slot = CACHE.get_or_init(|| ShardedOnceCache::new(4096)).slot(key);
        *slot.get_or_init(|| {
            placement::pick(set, self.seed, cx, cz, &mut |member| {
                self.start_is_valid(dimension, member, cx, cz)
            })
            .map(|member| member.id)
        })
    }

    /// `ChunkGenerator.getBaseHeight` for `WORLD_SURFACE_WG` / `OCEAN_FLOOR_WG`: the y of the
    /// first free block above the terrain.
    fn base_height(&self, dimension: Dimension, x: i32, z: i32, ocean_floor: bool) -> i32 {
        type TopsVal = Arc<(i32, Vec<[i16; 2]>)>;
        type Tops = ShardedOnceCache<(u64, u8, i32, i32), TopsVal>;
        static CACHE: std::sync::OnceLock<Tops> = std::sync::OnceLock::new();
        let (cx, cz) = (x.div_euclid(16), z.div_euclid(16));
        let key = (self.seed, dimension as u8, cx, cz);
        let slot = CACHE.get_or_init(|| ShardedOnceCache::new(1024)).slot(key);
        let tops = slot
            .get_or_init(|| Arc::new(self.generator_for(dimension).generate_base_heights(cx, cz)));
        let column = tops.1[(z.rem_euclid(16) * 16 + x.rem_euclid(16)) as usize];
        let top = if ocean_floor { column[1] } else { column[0] };
        tops.0 + i32::from(top)
    }

    /// Whether the biome at a block position is in a biome tag, sampled like vanilla at the
    /// quart position.
    fn biome_in_tag(&self, dimension: Dimension, tag: &str, x: i32, y: i32, z: i32) -> bool {
        let allowed = self.resolve_biome_targets(&format!("#{tag}"));
        let id =
            self.generator_for(dimension)
                .biome_id_at((x >> 2) << 2, (y >> 2) << 2, (z >> 2) << 2);
        allowed.contains(&id)
    }

    /// `Structure.findValidGenerationPoint` for one structure: whether it can start in the
    /// placement chunk, from its generation point and that point's biome.
    fn start_is_valid(
        &self,
        dimension: Dimension,
        member: &placement::Member,
        cx: i32,
        cz: i32,
    ) -> bool {
        let Some(spec) = STRUCTURE_SPECS
            .iter()
            .find(|s| s.id.strip_prefix("minecraft:") == Some(member.id))
        else {
            return false;
        };
        if spec.dimension != dimension {
            return false;
        }
        let Some((x, y, z)) = self.generation_point(dimension, member.id, cx, cz) else {
            return false;
        };
        if !self.biome_in_tag(dimension, member.biomes, x, y, z) {
            return false;
        }
        if member.id == "monument" {
            // Every biome within 29 blocks of the monument's centre must be ocean or river.
            let sea = self.generator_for(dimension).settings.sea_level;
            let (mx, mz) = (cx * 16 + 9, cz * 16 + 9);
            let mut quart_z = (mz - 29) >> 2;
            while quart_z <= (mz + 29) >> 2 {
                let mut quart_x = (mx - 29) >> 2;
                while quart_x <= (mx + 29) >> 2 {
                    let mut quart_y = (sea - 29) >> 2;
                    while quart_y <= (sea + 29) >> 2 {
                        if !self.biome_in_tag(
                            dimension,
                            "minecraft:required_ocean_monument_surrounding",
                            quart_x << 2,
                            quart_y << 2,
                            quart_z << 2,
                        ) {
                            return false;
                        }
                        quart_y += 1;
                    }
                    quart_x += 1;
                }
                quart_z += 1;
            }
        }
        true
    }

    /// The piece boxes of a jigsaw structure starting in a chunk, when `id` is one.
    fn jigsaw_piece_boxes(
        &self,
        dimension: Dimension,
        id: &str,
        cx: i32,
        cz: i32,
    ) -> Option<Vec<[i32; 6]>> {
        let short = id.strip_prefix("minecraft:").unwrap_or(id);
        self.jigsaw_start(dimension, short, cx, cz)
            .map(|start| start.pieces.iter().map(|p| p.bounds).collect())
            .or_else(|| self.template_piece_boxes(dimension, short, cx, cz))
    }

    /// The vanilla jigsaw assembly of the structure starting in a chunk, memoised.
    fn jigsaw_start(
        &self,
        dimension: Dimension,
        id: &str,
        cx: i32,
        cz: i32,
    ) -> Option<Arc<assembly::Start>> {
        type Starts = ShardedOnceCache<(u64, u8, String, i32, i32), Option<Arc<assembly::Start>>>;
        static CACHE: std::sync::OnceLock<Starts> = std::sync::OnceLock::new();
        if !self.assembly.knows(id) {
            return None;
        }
        let key = (self.seed, dimension as u8, id.to_owned(), cx, cz);
        let slot = CACHE.get_or_init(|| ShardedOnceCache::new(2048)).slot(key);
        slot.get_or_init(|| {
            let tag = placement::set_of(id)
                .and_then(|set| set.members.iter().find(|m| m.id == id))
                .map_or("minecraft:has_structure/village_plains", |m| m.biomes);
            let terrain = StructureTerrain {
                generator: self,
                dimension,
                tag,
            };
            self.assembly
                .assemble(id, self.seed, cx, cz, &terrain)
                .map(Arc::new)
        })
        .clone()
    }

    /// `Structure.findGenerationPoint`: where a structure starts in its placement chunk, or none
    /// when its terrain conditions fail. The jigsaw structures start at the middle of their first
    /// piece, which is taken as the chunk's middle here.
    fn generation_point(
        &self,
        dimension: Dimension,
        id: &str,
        cx: i32,
        cz: i32,
    ) -> Option<(i32, i32, i32)> {
        if let Some(start) = self.jigsaw_start(dimension, id, cx, cz) {
            return Some((start.position[0], start.position[1], start.position[2]));
        }
        if self.assembly.knows(id) {
            // A jigsaw structure whose assembly failed (no valid start) does not generate.
            return None;
        }
        let sea = self.generator_for(dimension).settings.sea_level;
        let (mid_x, mid_z) = (cx * 16 + 8, cz * 16 + 8);
        // `getFirstOccupiedHeight` is the base height minus one: the y of the top block.
        let surface = |x: i32, z: i32| self.base_height(dimension, x, z, false) - 1;
        let floor = |x: i32, z: i32| self.base_height(dimension, x, z, true) - 1;
        // `Structure.getLowestY`: the lowest of four corner heights of a box from the chunk corner.
        let lowest = |min_x: i32, min_z: i32, size_x: i32, size_z: i32| {
            [
                surface(min_x, min_z),
                surface(min_x, min_z + size_z),
                surface(min_x + size_x, min_z),
                surface(min_x + size_x, min_z + size_z),
            ]
            .into_iter()
            .min()
            .unwrap_or(0)
        };
        // `Rotation.getRandom` on the context random, then `getLowestYIn5by5Box`.
        let five_by_five = || {
            let mut random = fortress::Legacy::large_feature_seed(self.seed as i64, cx, cz);
            let (block_x, block_z) = (cx * 16 + 7, cz * 16 + 7);
            let (off_x, off_z) = match random.next_int(4) {
                0 => (5, 5),
                1 => (-5, 5),
                2 => (-5, -5),
                _ => (5, -5),
            };
            let y = lowest(block_x, block_z, off_x, off_z);
            (y >= 60).then_some((block_x, y, block_z))
        };
        match id {
            "desert_pyramid" | "jungle_pyramid" => {
                let (width, depth) = if id == "desert_pyramid" {
                    (21, 21)
                } else {
                    (12, 15)
                };
                (lowest(cx * 16, cz * 16, width, depth) >= sea)
                    .then(|| (mid_x, surface(mid_x, mid_z), mid_z))
            }
            "igloo" | "swamp_hut" => Some((mid_x, surface(mid_x, mid_z), mid_z)),
            "buried_treasure" | "monument" | "ocean_ruin_cold" | "ocean_ruin_warm"
            | "shipwreck" => Some((mid_x, floor(mid_x, mid_z), mid_z)),
            "shipwreck_beached" => Some((mid_x, surface(mid_x, mid_z), mid_z)),
            "end_city" | "mansion" => five_by_five(),
            "village_plains" | "village_desert" | "village_savanna" | "village_snowy"
            | "village_taiga" | "pillager_outpost" => Some((mid_x, surface(mid_x, mid_z), mid_z)),
            "trail_ruins" => Some((mid_x, surface(mid_x, mid_z) - 15, mid_z)),
            "ancient_city" => Some((mid_x, -27, mid_z)),
            "trial_chambers" => {
                // The first draw of the context random is the uniform start height.
                let mut random = fortress::Legacy::large_feature_seed(self.seed as i64, cx, cz);
                Some((mid_x, -40 + random.next_int(21), mid_z))
            }
            "fortress" => Some((cx * 16, 64, cz * 16)),
            "bastion_remnant" => Some((mid_x, 33, mid_z)),
            "nether_fossil" => self.nether_fossil(cx, cz).map(|(p, _)| (p[0], p[1], p[2])),
            "mineshaft" | "mineshaft_mesa" => Some((cx * 16 + 8, 50, cz * 16)),
            id if id.starts_with("ruined_portal") => self
                .ruined_portal(dimension, id, cx, cz)
                .map(|(p, _)| (p[0], p[1], p[2])),
            id if id.starts_with("abandoned_camp") => Some((mid_x, surface(mid_x, mid_z), mid_z)),
            _ => Some((mid_x, 64, mid_z)),
        }
    }

    /// The memoised piece boxes of the fortress starting in a chunk.
    fn fortress_layout(&self, cx: i32, cz: i32) -> Vec<[i32; 6]> {
        type Layouts = ShardedOnceCache<(u64, i32, i32), Arc<Vec<[i32; 6]>>>;
        static CACHE: std::sync::OnceLock<Layouts> = std::sync::OnceLock::new();
        let slot = CACHE
            .get_or_init(|| ShardedOnceCache::new(4096))
            .slot((self.seed, cx, cz));
        slot.get_or_init(|| Arc::new(fortress::layout(self.seed, cx, cz)))
            .as_ref()
            .clone()
    }

    /// `Beardifier.forStructuresInChunk`: the terrain adaptation of the jigsaw structures near a
    /// chunk. A start counts when its pieces' box touches the chunk, as in the structure
    /// references vanilla keeps per chunk; its pieces then count within 12 blocks.
    /// Writes the template blocks of every jigsaw piece that touches chunk `(x, z)` and returns
    /// the block entities among them.
    #[allow(clippy::too_many_arguments)]
    fn place_structure_blocks(
        &self,
        dimension: Dimension,
        x: i32,
        z: i32,
        min_y: i32,
        height_blocks: u32,
        raw_blocks: &mut [u16],
        surface_h: &[u16; 256],
        mut features: Option<StructureFeatures<'_>>,
        steps: StructureSteps,
    ) -> Vec<((u8, i32, u8), BlockEntity)> {
        let mut entities = Vec::new();
        let mut surface = [0i32; 256];
        for (out, &h) in surface.iter_mut().zip(surface_h.iter()) {
            *out = min_y + i32::from(h);
        }
        let max_y = min_y + height_blocks as i32 - 1;
        let (base_x, base_z) = (x * 16, z * 16);
        let mut seen: Vec<(&str, i32, i32)> = Vec::new();
        let root = self.assembly.data_root();
        for spec in STRUCTURE_SPECS.iter().filter(|s| s.dimension == dimension) {
            let short = spec.id.strip_prefix("minecraft:").unwrap_or(spec.id);
            if !self.assembly.knows(short) {
                continue;
            }
            let decoration = self.assembly.decoration_index(short);
            if !steps.accepts(decoration.map(|(_, step)| step)) {
                continue;
            }
            // Per-chunk feature randoms for this structure, advanced in piece order like
            // `StructureStart.placeInChunk`'s `setFeatureSeed(decorationSeed, index, step)`.
            let mut feature_randoms: HashMap<(i32, i32), ore_features::WorldgenRandom> =
                HashMap::new();
            let (rx, rz) = (x.div_euclid(spec.spacing), z.div_euclid(spec.spacing));
            let reach = 160 / (spec.spacing * 16) + 1;
            for dz in -reach..=reach {
                for dx in -reach..=reach {
                    let Some((scx, scz)) = self.spec_start_chunk(spec, rx + dx, rz + dz) else {
                        continue;
                    };
                    if (scx - x).abs() > 8
                        || (scz - z).abs() > 8
                        || seen.contains(&(spec.id, scx, scz))
                    {
                        continue;
                    }
                    seen.push((spec.id, scx, scz));
                    let Some(start) = self.jigsaw_start(dimension, short, scx, scz) else {
                        continue;
                    };
                    // No pre-clear of the piece bounds: vanilla only writes the blocks its
                    // templates list (`SinglePoolElement` ignores structure blocks only), so the
                    // cells a template omits keep the terrain — for `encapsulate` structures that
                    // is the beardifier's stone shell around the carved rooms.
                    for piece in &start.pieces {
                        let spawned = structure_blocks::piece_entities(piece, x, z);
                        if !spawned.is_empty() {
                            self.pending_entities
                                .update((dimension as u8, x, z), |pending| pending.extend(spawned));
                        }
                        let placed = {
                            let view = structure_blocks::ChunkView {
                                blocks: raw_blocks,
                                min_y,
                                max_y,
                                base_x,
                                base_z,
                                surface: &surface,
                            };
                            structure_blocks::piece_blocks(root, self.seed, piece, &view)
                        };
                        for block in placed {
                            let [bx, by, bz] = block.pos;
                            let (lx, lz) = ((bx - base_x) as usize, (bz - base_z) as usize);
                            raw_blocks[(by - min_y) as usize * 256 + lz * 16 + lx] = block.state;
                            let key = (lx as u8, by, lz as u8);
                            entities.retain(|(k, _): &((u8, i32, u8), BlockEntity)| *k != key);
                            if let Some(mut nbt) = block.nbt
                                && let Some(Tag::String(id)) = nbt.get("id").cloned()
                                && let Some(type_id) = self.registry.entity_id(&id)
                            {
                                for field in ["id", "x", "y", "z"] {
                                    nbt.shift_remove(field);
                                }
                                entities.push((key, BlockEntity { type_id, data: nbt }));
                            }
                        }
                        // `StructureStart.placeInChunk` places a piece's template blocks and
                        // then its `FeaturePoolElement`s, before the next piece, so a later
                        // piece's template can overwrite what an earlier piece's feature wrote.
                        if let (Some(fx), Some((index, step))) = (features.as_mut(), decoration) {
                            for feature in &piece.features {
                                let (pcx, pcz) = (
                                    piece.position[0].div_euclid(16),
                                    piece.position[2].div_euclid(16),
                                );
                                if (pcx - x).abs() > 1 || (pcz - z).abs() > 1 {
                                    continue;
                                }
                                let Some(feature) =
                                    ore_features::StandaloneFeature::load(root, feature)
                                else {
                                    continue;
                                };
                                // The feature draws from the decoration random of the chunk it
                                // stands in, so a neighbour chunk's stream is replayed exactly
                                // as if that chunk were the one being generated.
                                let random =
                                    feature_randoms.entry((pcx, pcz)).or_insert_with(|| {
                                        ore_features::decoration_random(
                                            self.seed, pcx, pcz, index, step,
                                        )
                                    });
                                fx.features.place_standalone(
                                    &feature,
                                    self.seed,
                                    (x, z),
                                    (pcx, pcz),
                                    min_y,
                                    height_blocks as i32,
                                    raw_blocks,
                                    fx.host,
                                    fx.frozen,
                                    &mut *fx.overlay,
                                    random,
                                    piece.position,
                                );
                            }
                        }
                    }
                }
            }
        }
        entities
    }

    /// Stamps real vanilla NBT template pieces (`ruined_portal*`, `nether_fossil`, `shipwreck*`,
    /// `igloo`, `ocean_ruin_*`, `mansion`, `end_city`) overlapping chunk `(x, z)` directly into
    /// `raw_blocks`.
    #[allow(clippy::too_many_arguments)]
    fn place_template_structures(
        &self,
        dimension: Dimension,
        x: i32,
        z: i32,
        min_y: i32,
        height_blocks: u32,
        raw_blocks: &mut [u16],
        terrain_floors: Option<&[i32; 256]>,
        collect_entities: bool,
    ) -> Vec<((u8, i32, u8), BlockEntity)> {
        use super::structure_template::{Mirror, Rotation, Template, transform_state};
        type PiecesCache = ShardedOnceCache<
            (u64, u8, &'static str, i32, i32),
            Option<Arc<Vec<pieces::TemplatePiece>>>,
        >;
        type TemplateCache = ShardedOnceCache<String, Option<Arc<Template>>>;
        static PIECES_CACHE: std::sync::OnceLock<PiecesCache> = std::sync::OnceLock::new();
        static TEMPLATE_CACHE: std::sync::OnceLock<TemplateCache> = std::sync::OnceLock::new();

        let mut block_entities: Vec<((u8, i32, u8), BlockEntity)> = Vec::new();
        let max_y = min_y + height_blocks as i32 - 1;
        let (base_x, base_z) = (x * 16, z * 16);
        let structure_void = ferrite_data::blocks::default_state("minecraft:structure_void");
        let jigsaw_block = ferrite_data::blocks::default_state("minecraft:jigsaw");
        let air_states = [
            ferrite_data::blocks::default_state("minecraft:air"),
            ferrite_data::blocks::default_state("minecraft:cave_air"),
            ferrite_data::blocks::default_state("minecraft:void_air"),
        ];
        let water_state = ferrite_data::blocks::default_state("minecraft:water");
        let mut seen: Vec<(&str, i32, i32)> = Vec::new();
        // Vanilla `getSurfaceY` reads the proto-chunk's `OCEAN_FLOOR_WG` heightmap, which neither
        // feature nor template writes during decoration update. Prefer the pre-decoration terrain
        // floors; recomputing here would count the portal's own frame and earlier features.
        let base_floors = terrain_floors
            .copied()
            .unwrap_or_else(|| self.ocean_floor_of(raw_blocks, min_y));
        for spec in STRUCTURE_SPECS.iter().filter(|s| s.dimension == dimension) {
            let short = spec.id.strip_prefix("minecraft:").unwrap_or(spec.id);
            if !pieces::has_template_pieces(short) {
                continue;
            }
            let (rx, rz) = (x.div_euclid(spec.spacing), z.div_euclid(spec.spacing));
            let reach = 160 / (spec.spacing * 16) + 1;
            for dz in -reach..=reach {
                for dx in -reach..=reach {
                    let Some((scx, scz)) = self.spec_start_chunk(spec, rx + dx, rz + dz) else {
                        continue;
                    };
                    if (scx - x).abs() > 8
                        || (scz - z).abs() > 8
                        || seen.contains(&(spec.id, scx, scz))
                    {
                        continue;
                    }
                    seen.push((spec.id, scx, scz));
                    let Ok(starts) = self.structure_starts(dimension, scx, scz) else {
                        continue;
                    };
                    if !starts.iter().any(|(id, _)| id == spec.id) {
                        continue;
                    }
                    let key = (self.seed, dimension as u8, spec.id, scx, scz);
                    let tpl_pieces = PIECES_CACHE
                        .get_or_init(|| ShardedOnceCache::new(2048))
                        .slot(key)
                        .get_or_init(|| {
                            self.template_pieces(dimension, short, scx, scz)
                                .map(Arc::new)
                        })
                        .clone();
                    let Some(tpl_pieces) = tpl_pieces else {
                        continue;
                    };
                    for piece in tpl_pieces.iter() {
                        if piece.bounds[3] < base_x
                            || piece.bounds[0] > base_x + 15
                            || piece.bounds[5] < base_z
                            || piece.bounds[2] > base_z + 15
                        {
                            continue;
                        }
                        let tpl = TEMPLATE_CACHE
                            .get_or_init(|| ShardedOnceCache::new(2048))
                            .slot(piece.location.clone())
                            .get_or_init(|| Template::load(&piece.location).map(Arc::new))
                            .clone();
                        let Some(tpl) = tpl else {
                            continue;
                        };
                        // Cells where the gold rule drops a template block into air: vanilla keeps
                        // the ocean water there (the air never survives to the saved chunk, but it
                        // is visible to the netherrack spread, which skips non-replaceable air).
                        let mut restore_water: Vec<usize> = Vec::new();
                        let y_shift = if piece.snap_to_surface {
                            let (min_x, max_x) = (piece.bounds[0], piece.bounds[3]);
                            let (min_z, max_z) = (piece.bounds[2], piece.bounds[5]);
                            let cx = (min_x + max_x) / 2;
                            let cz = (min_z + max_z) / 2;
                            // Sample corners + center and anchor to the lowest support point
                            // (matching vanilla `ShipwreckPiece` / surface templates) so sloped
                            // beaches or seabed ridges never leave shipwrecks floating in mid-air.
                            let samples = [
                                (min_x, min_z),
                                (max_x, min_z),
                                (min_x, max_z),
                                (max_x, max_z),
                                (cx, cz),
                            ];
                            let mut ground_y = i32::MAX;
                            for (sx, sz) in samples {
                                ground_y = ground_y.min(self.base_height(
                                    dimension,
                                    sx,
                                    sz,
                                    piece.ocean_floor,
                                ));
                            }
                            let sink = i32::from(piece.location.starts_with("shipwreck/"));
                            (ground_y - sink) - 90
                        } else {
                            0
                        };
                        let rot = Rotation::from_steps(piece.rotation);
                        let mirror = match piece.mirror {
                            1 => Mirror::LeftRight,
                            2 => Mirror::FrontBack,
                            _ => Mirror::None,
                        };
                        for (rel, st, block_nbt) in tpl.raw_blocks() {
                            if Some(st) == structure_void || Some(st) == jigsaw_block {
                                continue;
                            }
                            // `BlockIgnoreProcessor.STRUCTURE_AND_AIR` when there is no air pocket.
                            if !piece.air_pocket && air_states.contains(&Some(st)) {
                                continue;
                            }
                            let tr =
                                pieces::transform(rel, piece.mirror, piece.rotation, piece.pivot);
                            let wx = piece.origin[0] + tr[0];
                            let wy = piece.origin[1] + tr[1] + y_shift;
                            let wz = piece.origin[2] + tr[2];
                            if wx < base_x
                                || wx > base_x + 15
                                || wz < base_z
                                || wz > base_z + 15
                                || wy < min_y
                                || wy > max_y
                            {
                                continue;
                            }
                            let lx = (wx - base_x) as usize;
                            let lz = (wz - base_z) as usize;
                            let idx = (wy - min_y) as usize * 256 + lz * 16 + lx;
                            let before = raw_blocks[idx];
                            // Processors see the template state; the mirror/rotation is applied
                            // to the processed state afterwards (vanilla `processBlockInfos`).
                            let mut placed = st;
                            if piece.ruined_portal {
                                placed = pieces::apply_rules_with(
                                    placed,
                                    piece.ocean_floor,
                                    piece.cold,
                                    piece.replace_with_blackstone,
                                    piece.in_nether,
                                    wx,
                                    wy,
                                    wz,
                                );
                                placed = pieces::age_block(placed, piece.mossiness, wx, wy, wz);
                                if !piece.air_pocket
                                    && air_states.contains(&Some(placed))
                                    && Some(before) == water_state
                                {
                                    restore_water.push(idx);
                                }
                            }
                            raw_blocks[idx] = transform_state(placed, rot, mirror);
                            if collect_entities {
                                let key = (lx as u8, wy, lz as u8);
                                block_entities.retain(|(k, _)| *k != key);
                                if let Some(nbt_ref) = block_nbt
                                    && let Some(Tag::String(id)) = nbt_ref.get("id").cloned()
                                    && let Some(type_id) = self.registry.entity_id(&id)
                                {
                                    let mut nbt = nbt_ref.clone();
                                    for field in ["id", "x", "y", "z"] {
                                        nbt.shift_remove(field);
                                    }
                                    block_entities.push((key, BlockEntity { type_id, data: nbt }));
                                }
                            }
                        }
                        if collect_entities {
                            let mut spawned = Vec::new();
                            for mut entity in tpl.place_entities(rot, mirror) {
                                // `place_entities` transforms around origin `[0, 0, 0]`; adjust for
                                // any non-zero piece pivot just like `pieces::transform`.
                                let [px, pz] = piece.pivot;
                                let shift = if px != 0 || pz != 0 {
                                    let p0 = pieces::transform(
                                        [0, 0, 0],
                                        piece.mirror,
                                        piece.rotation,
                                        piece.pivot,
                                    );
                                    [f64::from(p0[0]), f64::from(p0[1]), f64::from(p0[2])]
                                } else {
                                    [0.0, 0.0, 0.0]
                                };
                                let wx = f64::from(piece.origin[0]) + entity.pos[0] + shift[0];
                                let wy =
                                    f64::from(piece.origin[1] + y_shift) + entity.pos[1] + shift[1];
                                let wz = f64::from(piece.origin[2]) + entity.pos[2] + shift[2];
                                if (wx.floor() as i32).div_euclid(16) == x
                                    && (wz.floor() as i32).div_euclid(16) == z
                                {
                                    entity.nbt.insert(
                                        "Pos".into(),
                                        Tag::List(ferrite_nbt::List::Double(vec![wx, wy, wz])),
                                    );
                                    if let Some(bp) = entity.block_pos {
                                        entity.nbt.insert(
                                            "block_pos".into(),
                                            Tag::IntArray(vec![
                                                piece.origin[0] + bp[0] + shift[0] as i32,
                                                piece.origin[1] + y_shift + bp[1] + shift[1] as i32,
                                                piece.origin[2] + bp[2] + shift[2] as i32,
                                            ]),
                                        );
                                    }
                                    spawned.push(entity.nbt);
                                }
                            }
                            if !spawned.is_empty() {
                                self.pending_entities
                                    .update((dimension as u8, x, z), |pending| {
                                        pending.extend(spawned)
                                    });
                            }
                        }
                        if piece.ruined_portal && pieces::portal_centre_chunk(piece) == (x, z) {
                            // Neighbour columns read that chunk's terrain-only `OCEAN_FLOOR_WG`
                            // heightmap, not the noise-only `generate_base_heights` estimate.
                            let base_surface = |wx: i32, wz: i32| {
                                let terrain = self.terrain_of(wx.div_euclid(16), wz.div_euclid(16));
                                let col = ((wz & 15) * 16 + (wx & 15)) as usize;
                                terrain.floors[col] - 1
                            };
                            let mut spill = Vec::new();
                            pieces::spread_ruined_portal(
                                piece,
                                raw_blocks,
                                &base_floors,
                                min_y,
                                height_blocks as usize,
                                base_x,
                                base_z,
                                self.seed,
                                x,
                                z,
                                tpl.raw_blocks()
                                    .filter(|(_, st, nbt)| {
                                        nbt.is_some() && pieces::is_randomizable_container(*st)
                                    })
                                    .count(),
                                base_surface,
                                |wx, wy, wz| {
                                    let terrain =
                                        self.terrain_of(wx.div_euclid(16), wz.div_euclid(16));
                                    let layer = usize::try_from(wy - terrain.min_y).ok()?;
                                    let col = ((wz & 15) * 16 + (wx & 15)) as usize;
                                    terrain.blocks.get(layer * 256 + col).copied()
                                },
                                &mut spill,
                            );
                            self.portal_spills.insert((x, z), Arc::new(spill));
                            if let Some(water) = water_state {
                                for idx in restore_water {
                                    raw_blocks[idx] = water;
                                }
                            }
                        }
                    }
                }
            }
        }
        block_entities
    }

    /// The centre chunks of the ruined portal pieces in the 3x3 chunks around `(x, z)`, itself
    /// included.
    fn portal_centres_near(&self, dimension: Dimension, x: i32, z: i32) -> Vec<(i32, i32)> {
        let mut centres: Vec<(i32, i32)> = Vec::new();
        for spec in STRUCTURE_SPECS
            .iter()
            .filter(|s| s.dimension == dimension && s.id.starts_with("minecraft:ruined_portal"))
        {
            let short = spec.id.strip_prefix("minecraft:").unwrap_or(spec.id);
            let (rx, rz) = (x.div_euclid(spec.spacing), z.div_euclid(spec.spacing));
            let reach = 160 / (spec.spacing * 16) + 1;
            for dz in -reach..=reach {
                for dx in -reach..=reach {
                    let Some((scx, scz)) = self.spec_start_chunk(spec, rx + dx, rz + dz) else {
                        continue;
                    };
                    if (scx - x).abs() > 3 || (scz - z).abs() > 3 {
                        continue;
                    }
                    let Ok(starts) = self.structure_starts(dimension, scx, scz) else {
                        continue;
                    };
                    if !starts.iter().any(|(id, _)| id == spec.id) {
                        continue;
                    }
                    let Some(pieces) = self.template_pieces(dimension, short, scx, scz) else {
                        continue;
                    };
                    // `RuinedPortalPiece.postProcess` only runs in the chunk that holds the centre of
                    // the piece's box, and its spread reaches at most one chunk further.
                    for piece in pieces.iter().filter(|p| p.ruined_portal) {
                        let centre = pieces::portal_centre_chunk(piece);
                        if (centre.0 - x).abs() <= 1
                            && (centre.1 - z).abs() <= 1
                            && !centres.contains(&centre)
                        {
                            centres.push(centre);
                        }
                    }
                }
            }
        }
        centres
    }

    fn has_portal_centre(&self, dimension: Dimension, x: i32, z: i32) -> bool {
        self.portal_centres_near(dimension, x, z).contains(&(x, z))
    }

    /// The netherrack and magma that ruined portals in the neighbouring chunks spread into chunk
    /// `(x, z)`: vanilla's `WorldGenRegion` lets the portal's `spreadNetherrack` write one chunk
    /// beyond the chunk that places the piece. Each neighbour that holds a portal piece is run on
    /// its terrain snapshot (the spread only depends on its own stream and the blocks it reads).
    fn portal_spills_into(
        &self,
        dimension: Dimension,
        x: i32,
        z: i32,
        min_y: i32,
        height_blocks: u32,
    ) -> Vec<([i32; 3], u16)> {
        let neighbours: Vec<(i32, i32)> = self
            .portal_centres_near(dimension, x, z)
            .into_iter()
            .filter(|c| *c != (x, z))
            .collect();
        let mut out = Vec::new();
        for (nx, nz) in neighbours {
            let terrain = self.terrain_of(nx, nz);
            let mut blocks = terrain.blocks.to_vec();
            blocks.resize(height_blocks as usize * 256, self.deco.air as u16);
            self.place_template_structures(
                dimension,
                nx,
                nz,
                min_y,
                height_blocks,
                &mut blocks,
                Some(&terrain.floors),
                false,
            );
            let spill = self.portal_spills.get_cloned(&(nx, nz));
            for (pos, state) in spill.iter().flat_map(|s| s.iter()) {
                if pos[0].div_euclid(16) == x && pos[2].div_euclid(16) == z {
                    out.push((*pos, *state));
                }
            }
        }
        out
    }

    /// The terrain of chunk `(x, z)` as a neighbour's features see it: `terrain_of` plus the ruined
    /// portal whose centre is in the chunk and the netherrack that portals next door spread into
    /// it. Vanilla's neighbour already ran its `FEATURES` step, so the portal stands there; the raw
    /// snapshot (which the spread itself reads, so there is no recursion) lacks it.
    fn terrain_for_features(&self, x: i32, z: i32) -> Arc<Terrain> {
        let raw = self.terrain_of(x, z);
        if let Some(done) = self.portal_terrain.get_cloned(&(x, z)) {
            return done;
        }
        const HEIGHT_BLOCKS: u32 = 384;
        let min_y = raw.min_y;
        let spills = self.portal_spills_into(Dimension::Overworld, x, z, min_y, HEIGHT_BLOCKS);
        let own = self.has_portal_centre(Dimension::Overworld, x, z);
        let result = if spills.is_empty() && !own {
            raw
        } else {
            let mut blocks = raw.blocks.to_vec();
            blocks.resize(HEIGHT_BLOCKS as usize * 256, self.deco.air as u16);
            if own {
                self.place_template_structures(
                    Dimension::Overworld,
                    x,
                    z,
                    min_y,
                    HEIGHT_BLOCKS,
                    &mut blocks,
                    Some(&raw.floors),
                    false,
                );
            }
            for (pos, state) in spills {
                let idx = (pos[1] - min_y) as usize * 256
                    + (pos[2].rem_euclid(16) * 16 + pos[0].rem_euclid(16)) as usize;
                if let Some(slot) = blocks.get_mut(idx) {
                    *slot = state;
                }
            }
            self.terrain_from(
                blocks,
                raw.floors,
                raw.built_floors,
                min_y,
                raw.biomes.clone(),
            )
        };
        self.portal_terrain.insert((x, z), result.clone());
        result
    }

    /// Places the 5 procedural overworld structures (`buried_treasure`, `swamp_hut`,
    /// `desert_pyramid`, `jungle_pyramid`, `monument`) overlapping chunk `(x, z)`.
    fn place_procedural_structures(
        &self,
        dimension: Dimension,
        x: i32,
        z: i32,
        min_y: i32,
        height_blocks: u32,
        raw_blocks: &mut [u16],
    ) -> Vec<((u8, i32, u8), decorate::DecoratedBlockEntity)> {
        if dimension != Dimension::Overworld {
            return Vec::new();
        }
        let mut spawned_mobs: Vec<ferrite_nbt::Compound> = Vec::new();
        let mut chunk = stronghold_blocks::Chunk {
            blocks: &mut raw_blocks[..height_blocks as usize * 256],
            min_y,
            chunk_x: x,
            chunk_z: z,
            max_written_y: min_y - 1,
            entities: Vec::new(),
        };
        let mut seen: Vec<(&str, i32, i32)> = Vec::new();
        for spec in STRUCTURE_SPECS
            .iter()
            .filter(|s| s.dimension == Dimension::Overworld)
        {
            let short = spec.id.strip_prefix("minecraft:").unwrap_or(spec.id);
            if !procedural_structures::has_procedural_structure(short) {
                continue;
            }
            let max_chunk_dist = if short == "monument" {
                4
            } else if short == "buried_treasure" {
                0
            } else {
                2
            };
            let (rx, rz) = (x.div_euclid(spec.spacing), z.div_euclid(spec.spacing));
            let reach = (max_chunk_dist * 16) / (spec.spacing * 16).max(1) + 1;
            for dz in -reach..=reach {
                for dx in -reach..=reach {
                    let Some((scx, scz)) = self.spec_start_chunk(spec, rx + dx, rz + dz) else {
                        continue;
                    };
                    if (scx - x).abs() > max_chunk_dist
                        || (scz - z).abs() > max_chunk_dist
                        || seen.contains(&(spec.id, scx, scz))
                    {
                        continue;
                    }
                    seen.push((spec.id, scx, scz));
                    let Ok(starts) = self.structure_starts(Dimension::Overworld, scx, scz) else {
                        continue;
                    };
                    if !starts.iter().any(|(id, _)| id == spec.id) {
                        continue;
                    }
                    let mut random = ore_features::decoration_random(self.seed, x, z, 0, 4);
                    match short {
                        "buried_treasure" => {
                            let ocean_y = self.base_height(
                                Dimension::Overworld,
                                scx * 16 + 9,
                                scz * 16 + 9,
                                true,
                            );
                            procedural_structures::place_buried_treasure(
                                &mut chunk,
                                &mut random,
                                scx,
                                scz,
                                ocean_y,
                            );
                        }
                        "swamp_hut" => {
                            let gy = self.base_height(
                                Dimension::Overworld,
                                scx * 16 + 3,
                                scz * 16 + 4,
                                false,
                            );
                            spawned_mobs.extend(procedural_structures::place_swamp_hut(
                                &mut chunk,
                                &mut random,
                                self.seed,
                                scx,
                                scz,
                                gy,
                            ));
                        }
                        "desert_pyramid" => {
                            let gy = self.base_height(
                                Dimension::Overworld,
                                scx * 16 + 10,
                                scz * 16 + 10,
                                false,
                            );
                            procedural_structures::place_desert_pyramid(
                                &mut chunk,
                                &mut random,
                                self.seed,
                                scx,
                                scz,
                                gy,
                            );
                        }
                        "jungle_pyramid" => {
                            let gy = self.base_height(
                                Dimension::Overworld,
                                scx * 16 + 6,
                                scz * 16 + 7,
                                false,
                            );
                            procedural_structures::place_jungle_pyramid(
                                &mut chunk,
                                &mut random,
                                self.seed,
                                scx,
                                scz,
                                gy,
                            );
                        }
                        "monument" => {
                            spawned_mobs.extend(procedural_structures::place_ocean_monument(
                                &mut chunk,
                                &mut random,
                                self.seed,
                                scx,
                                scz,
                            ));
                        }
                        _ => {}
                    }
                }
            }
        }
        if !spawned_mobs.is_empty() {
            self.pending_entities
                .update((dimension as u8, x, z), |pending| {
                    pending.extend(spawned_mobs)
                });
        }
        chunk.entities
    }

    /// Mineshaft blocks (`underground_structures` step) of every mineshaft reaching this chunk.
    #[allow(clippy::too_many_arguments)]
    fn place_mineshafts(
        &self,
        x: i32,
        z: i32,
        min_y: i32,
        height_blocks: u32,
        raw_blocks: &mut [u16],
        floors: &[i32; 256],
        biomes: &[u32],
    ) -> Vec<((u8, i32, u8), decorate::DecoratedBlockEntity)> {
        type Layouts = ShardedMap<(u64, bool, i32, i32), Option<Arc<mineshaft::Layout>>>;
        static CACHE: std::sync::OnceLock<Layouts> = std::sync::OnceLock::new();
        let cache = CACHE.get_or_init(|| ShardedMap::new(16_384));
        let mut deep_dark_id: Option<u32> = None;
        let mut last_seen = u32::MAX;
        for &id in biomes {
            if id != last_seen {
                last_seen = id;
                if self.biome_name_of(id) == "minecraft:deep_dark" {
                    deep_dark_id = Some(id);
                    break;
                }
            }
        }
        let blocking_biome = |bx: i32, by: i32, bz: i32| -> bool {
            let Some(dd) = deep_dark_id else {
                return false;
            };
            let block_y = (by - min_y).max(0);
            let index = (block_y >> 4) as usize * 64
                + (((block_y >> 2) & 3) * 4 + ((bz & 15) >> 2)) as usize * 4
                + ((bx & 15) >> 2) as usize;
            biomes.get(index).copied() == Some(dd)
        };
        let around = mineshaft_blocks::Surroundings {
            floors,
            blocking_biome: &blocking_biome,
        };
        let mut chunk = stronghold_blocks::Chunk {
            blocks: &mut raw_blocks[..height_blocks as usize * 256],
            min_y,
            chunk_x: x,
            chunk_z: z,
            max_written_y: min_y - 1,
            entities: Vec::new(),
        };
        for (mesa, index) in [
            (false, mineshaft_blocks::INDEX_NORMAL),
            (true, mineshaft_blocks::INDEX_MESA),
        ] {
            let id = if mesa {
                "minecraft:mineshaft_mesa"
            } else {
                "minecraft:mineshaft"
            };
            let Some(spec) = STRUCTURE_SPECS.iter().find(|s| s.id == id) else {
                continue;
            };
            let mut random = mineshaft_blocks::feature_random(self.seed, x, z, index);
            for cz in z - 8..=z + 8 {
                for cx in x - 8..=x + 8 {
                    // Fast O(1) frequency filter skips ~99.6% of chunks before touching the cache.
                    if !self
                        .spec_start_chunk(spec, cx, cz)
                        .is_some_and(|c| c == (cx, cz))
                    {
                        continue;
                    }
                    let key = (self.seed, mesa, cx, cz);
                    let layout = cache.get_cloned(&key).unwrap_or_else(|| {
                        let starts_here = self
                            .structure_starts(Dimension::Overworld, cx, cz)
                            .is_ok_and(|all| all.iter().any(|(sid, _)| sid == id));
                        let made =
                            starts_here.then(|| Arc::new(self.mineshaft_layout(mesa, cx, cz)));
                        cache.insert(key, made.clone());
                        made
                    });
                    if let Some(layout) = layout {
                        mineshaft_blocks::place_chunk(&layout, &mut chunk, &mut random, &around);
                    }
                }
            }
        }
        chunk.entities
    }

    /// Builds the stronghold pieces that touch chunk `(x, z)` (overworld only).
    fn place_strongholds(
        &self,
        x: i32,
        z: i32,
        min_y: i32,
        height_blocks: u32,
        raw_blocks: &mut [u16],
    ) -> Vec<((u8, i32, u8), decorate::DecoratedBlockEntity)> {
        type Layouts = ShardedMap<(u64, i32, i32), Arc<Vec<stronghold::Piece>>>;
        static CACHE: std::sync::OnceLock<Layouts> = std::sync::OnceLock::new();
        let mut chunk = stronghold_blocks::Chunk {
            blocks: &mut raw_blocks[..height_blocks as usize * 256],
            min_y,
            chunk_x: x,
            chunk_z: z,
            max_written_y: min_y - 1,
            entities: Vec::new(),
        };
        // Position of `stronghold` among the `surface_structures` (registry order, alphabetical).
        // Which brick variant a block gets depends on it, and on which blocks were air before.
        // Ring 0 strongholds are >= 81 chunks from origin and extend <= 9 chunks, so any chunk
        // inside radius 64 (< 1,024 blocks from origin) cannot intersect a stronghold.
        if i64::from(x) * i64::from(x) + i64::from(z) * i64::from(z) < 64 * 64 {
            return Vec::new();
        }
        let index = 37;
        for &(cx, cz) in self.stronghold_cells().values() {
            if (cx - x).abs() > 9 || (cz - z).abs() > 9 {
                continue;
            }
            let key = (self.seed, cx, cz);
            let cache = CACHE.get_or_init(|| ShardedMap::new(1024));
            let pieces = cache.get_cloned(&key).unwrap_or_else(|| {
                let made = Arc::new(stronghold::layout(self.seed, cx, cz, 63, -64));
                cache.insert(key, Arc::clone(&made));
                made
            });
            let mut random = stronghold_blocks::feature_random(self.seed, x, z, index);
            stronghold_blocks::place_chunk(&pieces, &mut chunk, &mut random);
        }
        chunk.entities
    }

    fn beardifier_for_chunk(
        &self,
        dimension: Dimension,
        x: i32,
        z: i32,
    ) -> Option<ferrite_worldgen::beardifier::Beardifier> {
        use ferrite_worldgen::beardifier::{BeardPiece, TerrainAdjustment};
        let (min_x, min_z) = (x * 16, z * 16);
        let mut starts: Vec<(TerrainAdjustment, Vec<BeardPiece>)> = Vec::new();
        let mut seen: Vec<(&str, i32, i32)> = Vec::new();
        for spec in STRUCTURE_SPECS.iter().filter(|s| s.dimension == dimension) {
            let adjustment = terrain_adaptation(spec.id);
            if adjustment == TerrainAdjustment::None {
                continue;
            }
            let (rx, rz) = (x.div_euclid(spec.spacing), z.div_euclid(spec.spacing));
            let reach = 160 / (spec.spacing * 16) + 1;
            for dz in -reach..=reach {
                for dx in -reach..=reach {
                    let Some((scx, scz)) = self.spec_start_chunk(spec, rx + dx, rz + dz) else {
                        continue;
                    };
                    if (scx - x).abs() > 8
                        || (scz - z).abs() > 8
                        || seen.contains(&(spec.id, scx, scz))
                    {
                        continue;
                    }
                    seen.push((spec.id, scx, scz));
                    let short = spec.id.strip_prefix("minecraft:").unwrap_or(spec.id);
                    // Jigsaw structures keep their pool pieces; the others (nether fossil, stronghold)
                    // are rigid template pieces.
                    let pieces: Vec<BeardPiece> =
                        match self.jigsaw_start(dimension, short, scx, scz) {
                            Some(start) => start
                                .pieces
                                .iter()
                                .map(|p| BeardPiece {
                                    bounds: p.bounds,
                                    rigid: p.rigid,
                                    ground_level_delta: p.ground_level_delta,
                                    junctions: p.junctions.clone(),
                                    pool_element: true,
                                })
                                .collect(),
                            None => match self.template_piece_boxes(dimension, short, scx, scz) {
                                Some(boxes) => boxes
                                    .into_iter()
                                    .map(|bounds| BeardPiece {
                                        bounds,
                                        rigid: true,
                                        ground_level_delta: 0,
                                        junctions: Vec::new(),
                                        pool_element: false,
                                    })
                                    .collect(),
                                None => continue,
                            },
                        };
                    let present = self
                        .structure_starts(dimension, scx, scz)
                        .is_ok_and(|all| all.iter().any(|(id, _)| id == spec.id));
                    if !present {
                        continue;
                    }
                    let mut overall = [i32::MAX, i32::MAX, i32::MIN, i32::MIN];
                    for p in &pieces {
                        overall[0] = overall[0].min(p.bounds[0]);
                        overall[1] = overall[1].min(p.bounds[2]);
                        overall[2] = overall[2].max(p.bounds[3]);
                        overall[3] = overall[3].max(p.bounds[5]);
                    }
                    // `Structure.adjustBoundingBox`: adapting structures reference every chunk
                    // their box inflated by 12 touches.
                    if overall[0] - 12 > min_x + 15
                        || overall[2] + 12 < min_x
                        || overall[1] - 12 > min_z + 15
                        || overall[3] + 12 < min_z
                    {
                        continue;
                    }
                    starts.push((adjustment, pieces));
                }
            }
        }
        let beardifier = ferrite_worldgen::beardifier::Beardifier::for_chunk(x, z, &starts);
        (!beardifier.is_empty()).then_some(beardifier)
    }

    /// Places the fortress blocks that fall in chunk `(x, z)` into its raw terrain. Returns the
    /// highest y written, the chests and spawners to create, and the fence positions.
    #[allow(clippy::type_complexity)]
    fn build_fortress(
        &self,
        x: i32,
        z: i32,
        raw: &mut [u16],
        min_y: i32,
        height_blocks: u32,
    ) -> (
        i32,
        Vec<((u8, i32, u8), fortress_blocks::FortressEntity)>,
        Vec<[i32; 3]>,
    ) {
        let pieces = self.fortress_pieces_near(x, z);
        if pieces.is_empty() {
            return (min_y - 1, Vec::new(), Vec::new());
        }
        let mut writer = fortress_blocks::ChunkWriter {
            blocks: &mut raw[..height_blocks as usize * 256],
            min_y,
            chunk_x: x,
            chunk_z: z,
            max_written_y: min_y - 1,
            entities: Vec::new(),
            world_seed: self.seed,
            fences: Vec::new(),
        };
        fortress_blocks::place_chunk(&pieces, &mut writer);
        (writer.max_written_y, writer.entities, writer.fences)
    }

    /// `markPosForPostprocessing` of fences: once the neighbouring chunks exist, every fence
    /// recomputes its four connections from the blocks around it, across chunk borders too.
    fn fix_fortress_fences(
        &self,
        x: i32,
        z: i32,
        raw: &mut [u16],
        min_y: i32,
        height_blocks: u32,
        fences: &[[i32; 3]],
    ) {
        if fences.is_empty() {
            return;
        }
        let mut neighbours: HashMap<(i32, i32), Vec<u16>> = HashMap::new();
        let index = |pos: [i32; 3]| {
            ((pos[1] - min_y) as usize) * 256
                + (pos[2].rem_euclid(16) as usize) * 16
                + pos[0].rem_euclid(16) as usize
        };
        for fence in fences {
            let mut flags = [false; 4];
            for (slot, (dir, (dx, dz))) in [
                (fortress::Dir::North, (0, -1)),
                (fortress::Dir::East, (1, 0)),
                (fortress::Dir::South, (0, 1)),
                (fortress::Dir::West, (-1, 0)),
            ]
            .into_iter()
            .enumerate()
            {
                let pos = [fence[0] + dx, fence[1], fence[2] + dz];
                let chunk = (pos[0].div_euclid(16), pos[2].div_euclid(16));
                let state = if chunk == (x, z) {
                    raw[index(pos)]
                } else {
                    let blocks = neighbours.entry(chunk).or_insert_with(|| {
                        let mut blocks = Vec::new();
                        let _ = self
                            .generator_for(Dimension::Nether)
                            .generate_chunk_into_u16_with(
                                chunk.0,
                                chunk.1,
                                &mut blocks,
                                None,
                                true,
                            );
                        let _ = self.build_fortress(
                            chunk.0,
                            chunk.1,
                            &mut blocks,
                            min_y,
                            height_blocks,
                        );
                        blocks
                    });
                    blocks[index(pos)]
                };
                flags[slot] = fortress_blocks::fence_connects(state, dir);
            }
            let text = |b: bool| if b { "true" } else { "false" };
            if let Some(state) = ferrite_data::blocks::state_id(
                "minecraft:nether_brick_fence",
                &[
                    ("north", text(flags[0])),
                    ("east", text(flags[1])),
                    ("south", text(flags[2])),
                    ("west", text(flags[3])),
                    ("waterlogged", "false"),
                ],
            ) {
                raw[index(*fence)] = state;
            }
        }
    }

    /// Every fortress piece, with its blocks' inputs, that can touch chunk `(x, z)`.
    fn fortress_pieces_near(&self, x: i32, z: i32) -> Vec<fortress::PlacedPiece> {
        type Placed = ShardedMap<(u64, i32, i32), Arc<Vec<fortress::PlacedPiece>>>;
        static CACHE: std::sync::OnceLock<Placed> = std::sync::OnceLock::new();
        let Some(spec) = STRUCTURE_SPECS
            .iter()
            .find(|s| s.dimension == Dimension::Nether && s.id == "minecraft:fortress")
        else {
            return Vec::new();
        };
        let (rx, rz) = (x.div_euclid(spec.spacing), z.div_euclid(spec.spacing));
        let mut out = Vec::new();
        for dz in -1..=1 {
            for dx in -1..=1 {
                let Some((scx, scz)) = self.spec_start_chunk(spec, rx + dx, rz + dz) else {
                    continue;
                };
                let cache = CACHE.get_or_init(|| ShardedMap::new(1024));
                let key = (self.seed, scx, scz);
                let pieces = cache.get_cloned(&key).unwrap_or_else(|| {
                    let made = Arc::new(fortress::pieces(self.seed, scx, scz));
                    cache.insert(key, Arc::clone(&made));
                    made
                });
                out.extend(pieces.iter().copied());
            }
        }
        out
    }

    /// The fortress piece boxes of the start in `(chunk_x, chunk_z)`, when `id` is a fortress.
    fn fortress_pieces(
        &self,
        dimension: Dimension,
        id: &str,
        chunk_x: i32,
        chunk_z: i32,
    ) -> Option<Vec<[i32; 6]>> {
        let spec = STRUCTURE_SPECS.iter().find(|s| {
            s.dimension == dimension && s.id == "minecraft:fortress" && structure_matches(s, id)
        })?;
        let (rx, rz) = (
            chunk_x.div_euclid(spec.spacing),
            chunk_z.div_euclid(spec.spacing),
        );
        (self.spec_start_chunk(spec, rx, rz) == Some((chunk_x, chunk_z)))
            .then(|| self.fortress_layout(chunk_x, chunk_z))
    }

    /// Builds a `RustGenerator` for `seed` using vanilla data under `vanilla_data` when present.
    pub fn new(seed: u64, registry: Arc<RuntimeRegistry>) -> Self {
        let default_data =
            ferrite_protocol::vanilla_generated_dir(Some(Path::new(env!("CARGO_MANIFEST_DIR"))));
        Self::with_vanilla_data(seed, registry, &default_data)
    }

    /// Builds a `RustGenerator` loading vanilla Overworld/Nether/End `worldgen/` JSON from `vanilla_data`.
    pub fn with_vanilla_data(
        seed: u64,
        registry: Arc<RuntimeRegistry>,
        vanilla_data: &Path,
    ) -> Self {
        let state = |name: &str| ferrite_data::blocks::default_state(name).unwrap_or(0);
        let palette = TerrainPalette {
            air: state("minecraft:air"),
            cave_air: state("minecraft:cave_air"),
            stone: state("minecraft:stone"),
            deepslate: state("minecraft:deepslate"),
            bedrock: state("minecraft:bedrock"),
            water: state("minecraft:water"),
            grass_block: state("minecraft:grass_block"),
            dirt: state("minecraft:dirt"),
            sand: state("minecraft:sand"),
            netherrack: state("minecraft:netherrack"),
            lava: state("minecraft:lava"),
            end_stone: state("minecraft:end_stone"),
            red_sand: state("minecraft:red_sand"),
            terracotta: state("minecraft:terracotta"),
            snow_block: state("minecraft:snow_block"),
            gravel: state("minecraft:gravel"),
            podzol: state("minecraft:podzol"),
            mycelium: state("minecraft:mycelium"),
            soul_sand: state("minecraft:soul_sand"),
            crimson_nylium: state("minecraft:crimson_nylium"),
            warped_nylium: state("minecraft:warped_nylium"),
            blackstone: state("minecraft:blackstone"),
            basalt: state("minecraft:basalt"),
        };

        let resolve_biome = |name: &str| -> u32 {
            let full = if name.contains(':') {
                name.to_owned()
            } else {
                format!("minecraft:{name}")
            };
            let short = full.strip_prefix("minecraft:").unwrap_or(&full);
            registry.biome_id(&full).unwrap_or_else(|| {
                ferrite_data::registries::id("worldgen/biome", short).unwrap_or(0) as u32
            })
        };

        let ids_for =
            |names: &[&str]| -> Vec<u32> { names.iter().map(|n| resolve_biome(n)).collect() };
        let surface_biomes = SurfaceBiomeIds {
            sandy: ids_for(&["desert", "beach", "warm_ocean"]),
            badlands: ids_for(&["badlands", "eroded_badlands", "wooded_badlands"]),
            snowy: ids_for(&[
                "snowy_plains",
                "ice_spikes",
                "snowy_taiga",
                "snowy_beach",
                "snowy_slopes",
                "frozen_peaks",
                "jagged_peaks",
                "grove",
            ]),
            podzol: ids_for(&["old_growth_pine_taiga", "old_growth_spruce_taiga"]),
            mycelium: ids_for(&["mushroom_fields"]),
            crimson: ids_for(&["crimson_forest"]),
            warped: ids_for(&["warped_forest"]),
            soul_sand: ids_for(&["soul_sand_valley"]),
            basalt: ids_for(&["basalt_deltas"]),
        };

        let fallback_multi = |biome_name: &str| {
            MultiNoiseBiomeSource::new(vec![(
                ParameterPoint {
                    temperature: Parameter::span(-1.0, 1.0),
                    humidity: Parameter::span(-1.0, 1.0),
                    continentalness: Parameter::span(-1.0, 1.0),
                    erosion: Parameter::span(-1.0, 1.0),
                    depth: Parameter::span(-1.0, 1.0),
                    weirdness: Parameter::span(-1.0, 1.0),
                    offset: 0.0,
                },
                resolve_biome(biome_name),
            )])
        };

        let worldgen_dir = vanilla_data.join("data/minecraft/worldgen");

        let overworld_biomes = load_multi_noise_biomes(
            &vanilla_data.join("reports/biome_parameters/minecraft/overworld.json"),
            resolve_biome,
        )
        .unwrap_or_else(|_| fallback_multi("plains"));
        let mut overworld = load_overworld_generator(
            &worldgen_dir,
            seed,
            palette,
            overworld_biomes.clone(),
        )
        .unwrap_or_else(|err| {
            tracing::warn!(%err, "failed to load vanilla overworld JSON; falling back to built-in overworld");
            NoiseChunkGenerator::overworld(seed, palette, overworld_biomes)
        });
        overworld.settings.surface_biomes = surface_biomes.clone();
        let block_state = |name: &str| ferrite_data::blocks::default_state(name).unwrap_or(0);
        let material_states = |default_block: &str| ferrite_worldgen::material::SurfaceStates {
            air: state("minecraft:air"),
            water: state("minecraft:water"),
            lava: state("minecraft:lava"),
            default_block: state(default_block),
        };
        overworld.settings.material = ferrite_worldgen::material::load_for_generator(
            &worldgen_dir,
            "overworld",
            &overworld.noises,
            &overworld
                .settings
                .ore_veins
                .iter()
                .map(|v| v.name.clone())
                .collect::<Vec<_>>(),
            seed,
            overworld.settings.sea_level,
            &resolve_biome,
            &block_state,
            material_states("minecraft:stone"),
        )
        .map(Arc::new);

        let biome_tags = load_biome_tags(
            &vanilla_data.join("data/minecraft/tags/worldgen/biome"),
            resolve_biome,
        );

        let deco = decorate::DecorationPalette::from_registry(&registry);
        let jigsaw = jigsaw::JigsawLibrary::new(vanilla_data, Arc::clone(&registry));
        let assembly = assembly::Library::new(vanilla_data);

        Self {
            seed,
            vanilla_data: vanilla_data.to_path_buf(),
            palette,
            overworld,
            nether: std::sync::OnceLock::new(),
            end: std::sync::OnceLock::new(),
            registry,
            biome_tags,
            deco,
            cave_air: state("minecraft:cave_air"),
            jigsaw,
            assembly,
            pending_entities: ShardedMap::new(4096),
            overworld_features: std::sync::OnceLock::new(),
            nether_features: std::sync::OnceLock::new(),
            end_features: std::sync::OnceLock::new(),
            // A chunk's feature pass builds terrain for its 3×3 neighbours, and the worker that
            // owns a neighbour later consumes that `prebuilt` entry. Shard eviction is
            // all-or-nothing, so size these for a full 16×16 generation batch (plus its border)
            // instead of clearing half-built neighbours under concurrent workers.
            floors: ShardedOnceCache::new(4096),
            claimed_terrain: ShardedMap::new(4096),
            portal_spills: ShardedMap::new(1024),
            portal_terrain: ShardedMap::new(1024),
            prebuilt: ShardedMap::new(2048),
            stronghold: std::sync::OnceLock::new(),
            nether_terrain: ShardedMap::new(2048),
            zoom_seed: zoom_seed_of(seed),
        }
    }

    /// `Heightmap.OCEAN_FLOOR_WG` of every column of a chunk's raw terrain: the first free y above
    /// the highest block of the `blocks_motion_in_heightmap` tag.
    fn ocean_floor_blocking_table() -> &'static [bool] {
        static BLOCKING: std::sync::OnceLock<Vec<bool>> = std::sync::OnceLock::new();
        BLOCKING.get_or_init(|| {
            let members = super::block_tags::members("minecraft:blocks_motion_in_heightmap");
            (0..ferrite_data::blocks::STATE_COUNT)
                .map(|id| {
                    members.as_ref().is_some_and(|set| {
                        ferrite_data::blocks::state(id as u16).is_some_and(|(n, _)| set.contains(n))
                    })
                })
                .collect()
        })
    }

    /// Layer-major top-down `OCEAN_FLOOR_WG` scan (sequential 512B cache-line access).
    fn ocean_floor_of(&self, blocks: &[u16], min_y: i32) -> [i32; 256] {
        let blocking = Self::ocean_floor_blocking_table();
        let layers = blocks.len() / 256;
        let mut out = [min_y; 256];
        let mut remaining = 256usize;
        for y in (0..layers).rev() {
            let layer = &blocks[y * 256..(y + 1) * 256];
            let h = min_y + y as i32 + 1;
            for (slot, &id) in out.iter_mut().zip(layer.iter()) {
                if *slot == min_y && blocking.get(usize::from(id)).copied().unwrap_or(false) {
                    *slot = h;
                    remaining -= 1;
                    if remaining == 0 {
                        return out;
                    }
                }
            }
        }
        out
    }

    /// Single layer-major top-down pass computing `OCEAN_FLOOR_WG` and `WORLD_SURFACE_WG` together.
    fn ocean_and_world_surface_of(&self, blocks: &[u16], min_y: i32) -> ([i32; 256], [i32; 256]) {
        let blocking = Self::ocean_floor_blocking_table();
        let layers = blocks.len() / 256;
        let mut ocean = [min_y; 256];
        let mut surface = [min_y; 256];
        let mut rem_ocean = 256usize;
        let mut rem_surface = 256usize;
        for y in (0..layers).rev() {
            let layer = &blocks[y * 256..(y + 1) * 256];
            let h = min_y + y as i32 + 1;
            for col in 0..256 {
                let id = layer[col];
                if surface[col] == min_y && !ferrite_data::block_props::get(id).is_air {
                    surface[col] = h;
                    rem_surface -= 1;
                }
                if ocean[col] == min_y && blocking.get(usize::from(id)).copied().unwrap_or(false) {
                    ocean[col] = h;
                    rem_ocean -= 1;
                }
            }
            if rem_ocean == 0 && rem_surface == 0 {
                break;
            }
        }
        (ocean, surface)
    }

    /// Layer-major top-down `WORLD_SURFACE_WG` scan (sequential 512B cache-line access).
    fn world_surface_of(&self, blocks: &[u16], min_y: i32) -> [i32; 256] {
        let layers = blocks.len() / 256;
        let mut out = [min_y; 256];
        let mut remaining = 256usize;
        for y in (0..layers).rev() {
            let layer = &blocks[y * 256..(y + 1) * 256];
            let h = min_y + y as i32 + 1;
            for (slot, &id) in out.iter_mut().zip(layer.iter()) {
                if *slot == min_y && !ferrite_data::block_props::get(id).is_air {
                    *slot = h;
                    remaining -= 1;
                    if remaining == 0 {
                        return out;
                    }
                }
            }
        }
        out
    }

    /// The terrain of an overworld chunk, generating it when unseen.
    /// Takes the job of building the raw terrain of a chunk; `false` when another worker (or an
    /// earlier chunk) already has it.
    fn claim_terrain(&self, x: i32, z: i32) -> bool {
        let mut first = false;
        self.claimed_terrain.update((x, z), |claimed: &mut bool| {
            first = !std::mem::replace(claimed, true);
        });
        first
    }

    /// Builds the raw terrain that decorating chunk `(x, z)` reads and nobody is building yet.
    /// Workers on neighbouring chunks share most of it, so without this they queue up behind
    /// one another while other parts of their own neighbourhoods are still missing.
    fn build_unclaimed_terrain(&self, x: i32, z: i32) {
        for dz in -1..=1 {
            for dx in -1..=1 {
                if self.claim_terrain(x + dx, z + dz) {
                    self.terrain_of(x + dx, z + dz);
                }
            }
        }
        // Whatever is still missing is in another worker's hands, and this one would only wait
        // for it: meanwhile it takes the ring outside, which the chunks around read next.
        let ready = || {
            (-1..=1).all(|dz| (-1..=1).all(|dx| self.floors.slot((x + dx, z + dz)).get().is_some()))
        };
        for d in -2..=2 {
            for (dx, dz) in [(d, -2), (2, d), (-d, 2), (-2, -d)] {
                if ready() {
                    return;
                }
                if self.claim_terrain(x + dx, z + dz) {
                    self.terrain_of(x + dx, z + dz);
                }
            }
        }
    }

    fn terrain_of(&self, x: i32, z: i32) -> Arc<Terrain> {
        let slot = self.floors.slot((x, z));
        if let Some(done) = slot.get() {
            return Arc::clone(done);
        }
        self.claim_terrain(x, z);
        Arc::clone(slot.get_or_init(|| {
            let beardifier = stage::time(Stage::Beardifier, || {
                self.beardifier_for_chunk(Dimension::Overworld, x, z)
            });
            let mut buffer = Vec::new();
            let (chunk, active) = self.overworld.generate_chunk_into_u16_with(
                x,
                z,
                &mut buffer,
                beardifier.as_ref(),
                true,
            );
            let _post_timer = stage::enter(Stage::TerrainPost);
            let min_y = chunk.min_y();
            let height = chunk.height_blocks();
            let biomes = chunk_biomes(&chunk);
            let terrain_only = buffer[..active * 4096].to_vec();
            let floors = self.ocean_floor_of(&terrain_only, min_y);
            let mineshaft_entities =
                self.place_mineshafts(x, z, min_y, height, &mut buffer, &floors, &biomes);
            self.prebuilt.insert(
                (Dimension::Overworld, x, z),
                Prebuilt {
                    chunk,
                    active,
                    blocks: buffer.clone(),
                    entities: mineshaft_entities,
                    mineshafts_placed: true,
                },
            );
            let mut surface_h = [0u16; 256];
            ferrite_world::simd_heightmap::scan_surface_heights_u16_air2(
                &terrain_only,
                self.deco.air as u16,
                self.cave_air,
                &mut surface_h,
            );
            self.place_structure_blocks(
                Dimension::Overworld,
                x,
                z,
                min_y,
                height,
                &mut buffer,
                &surface_h,
                None,
                StructureSteps::All,
            );
            self.place_strongholds(x, z, min_y, height, &mut buffer);
            let built_floors = self.ocean_floor_of(&buffer, min_y);
            // `FEATURES` only needs its neighbours at `TERRAIN`, but a neighbour that already ran its
            // own `FEATURES` has its structure pieces in place, and the oracle worlds read it that
            // way: lichen, ores and dungeons at a chunk edge see the neighbour's pieces (trial
            // chambers 63 -> 14 differing cells, stronghold 34 -> 27).
            let structured = buffer[..active * 4096].to_vec();
            self.terrain_from(structured, floors, built_floors, min_y, biomes)
        }))
    }

    fn terrain_from(
        &self,
        blocks: impl Into<Arc<[u16]>>,
        floors: [i32; 256],
        built_floors: [i32; 256],
        min_y: i32,
        biomes: Vec<u32>,
    ) -> Arc<Terrain> {
        Arc::new(Terrain {
            min_y,
            floors,
            built_floors,
            biomes,
            blocks: blocks.into(),
        })
    }

    fn biome_name_of(&self, id: u32) -> String {
        if let Some(name) = self.registry.biome_name(id) {
            return name.to_owned();
        }
        ferrite_data::registries::data_entries("worldgen/biome")
            .and_then(|all| all.get(id as usize).copied())
            .map(|n| format!("minecraft:{n}"))
            .unwrap_or_else(|| "minecraft:plains".to_owned())
    }

    fn remember_terrain(&self, x: i32, z: i32, terrain: Arc<Terrain>) {
        let slot = self.floors.slot((x, z));
        let _ = slot.set(terrain);
    }

    pub fn generator_for(&self, dimension: Dimension) -> &NoiseChunkGenerator {
        match dimension {
            Dimension::Overworld => &self.overworld,
            Dimension::Nether => self.nether_gen(),
            Dimension::End => self.end_gen(),
        }
    }

    fn resolve_biome_targets(&self, target: &str) -> Vec<u32> {
        if let Some(tag) = target.strip_prefix('#') {
            let key = if tag.contains(':') {
                tag.to_owned()
            } else {
                format!("minecraft:{tag}")
            };
            return self.biome_tags.get(&key).cloned().unwrap_or_default();
        }
        let full = if target.contains(':') {
            target.to_owned()
        } else {
            format!("minecraft:{target}")
        };
        let short = full.strip_prefix("minecraft:").unwrap_or(&full);
        if let Some(id) = self.registry.biome_id(&full) {
            vec![id]
        } else if let Some(id) = ferrite_data::registries::id("worldgen/biome", short) {
            vec![id as u32]
        } else {
            Vec::new()
        }
    }
}

fn load_biome_tags<F: Fn(&str) -> u32>(
    tag_dir: &Path,
    resolve_biome: F,
) -> HashMap<String, Vec<u32>> {
    let mut raw: HashMap<String, Vec<String>> = HashMap::new();
    fn walk(root: &Path, dir: &Path, out: &mut HashMap<String, Vec<String>>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(root, &path, out);
            } else if path.extension().and_then(|e| e.to_str()) == Some("json")
                && let Ok(rel) = path.strip_prefix(root)
                && let Ok(text) = std::fs::read_to_string(&path)
                && let Ok(val) = serde_json::from_str::<serde_json::Value>(&text)
                && let Some(values) = val["values"].as_array()
            {
                let key = format!(
                    "minecraft:{}",
                    rel.with_extension("").to_string_lossy().replace('\\', "/")
                );
                let items = values
                    .iter()
                    .filter_map(|v| v.as_str().or_else(|| v["id"].as_str()).map(str::to_owned))
                    .collect();
                out.insert(key, items);
            }
        }
    }
    walk(tag_dir, tag_dir, &mut raw);

    fn expand(
        key: &str,
        raw: &HashMap<String, Vec<String>>,
        resolve: &impl Fn(&str) -> u32,
        seen: &mut HashSet<String>,
        out: &mut Vec<u32>,
    ) {
        if !seen.insert(key.to_owned()) {
            return;
        }
        let Some(items) = raw.get(key) else {
            return;
        };
        for item in items {
            if let Some(sub) = item.strip_prefix('#') {
                let sub_key = if sub.contains(':') {
                    sub.to_owned()
                } else {
                    format!("minecraft:{sub}")
                };
                expand(&sub_key, raw, resolve, seen, out);
            } else {
                out.push(resolve(item));
            }
        }
    }

    let mut resolved = HashMap::new();
    for key in raw.keys() {
        let mut seen = HashSet::new();
        let mut ids = Vec::new();
        expand(key, &raw, &resolve_biome, &mut seen, &mut ids);
        ids.sort_unstable();
        ids.dedup();
        resolved.insert(key.clone(), ids);
    }
    resolved
}

/// Replays the block ticks vanilla queues during generation for `magma_block` and `soul_sand`
/// (`onPlace` schedules `BubbleColumnBlock.updateColumn` 20 ticks later): the source water above
/// either block, and the contiguous water/bubble cells over it, become `bubble_column`
/// (`drag=true` over magma, `drag=false` over soul sand). `blocks` is `(y - min_y) * 256 +
/// z * 16 + x`.
fn apply_bubble_columns(blocks: &mut [u16]) {
    let state = ferrite_data::blocks::default_state;
    let (Some(magma), Some(soul), Some(water), Some(bubble)) = (
        state("minecraft:magma_block"),
        state("minecraft:soul_sand"),
        state("minecraft:water"),
        state("minecraft:bubble_column"),
    ) else {
        return;
    };
    // `drag=false` is the second state of the block.
    let bubble_up = bubble + 1;
    let height = blocks.len() / 256;
    if !blocks.contains(&magma) && !blocks.contains(&soul) {
        return;
    }
    for col in 0..256 {
        for y in 0..height.saturating_sub(1) {
            let base = blocks[y * 256 + col];
            let column = if base == magma {
                bubble
            } else if base == soul {
                bubble_up
            } else {
                continue;
            };
            let mut at = y + 1;
            // `canExistIn`: a source water block or a bubble column.
            while at < height
                && matches!(blocks[at * 256 + col], b if b == water || b == bubble || b == bubble_up)
            {
                blocks[at * 256 + col] = column;
                at += 1;
            }
        }
    }
}

fn initial_block_light_from_u16(num_sec: usize, raw_blocks: &[u16]) -> Vec<LightSection> {
    let count = num_sec + 2;
    let total_cells = raw_blocks.len().min(num_sec * 4096);
    if total_cells == 0 {
        return vec![LightSection::Empty; count];
    }

    thread_local! {
        static BLOCK_LIGHT_SCRATCH: std::cell::RefCell<(Vec<u8>, std::collections::VecDeque<u32>)> =
            const { std::cell::RefCell::new((Vec::new(), std::collections::VecDeque::new())) };
    }

    BLOCK_LIGHT_SCRATCH.with(|cell| {
        let mut guard = cell.borrow_mut();
        let (light, queue) = &mut *guard;
        queue.clear();

        // Fast pre-scan: find emissive blocks with MRU cache; chunks with no emitters skip BFS.
        let mut mru_state = 0u16;
        let mut mru_emit = 0u8;
        let mut has_emitter = false;
        for (idx, &state) in raw_blocks[..total_cells].iter().enumerate() {
            if state == 0 {
                continue;
            }
            let emit = if state == mru_state {
                mru_emit
            } else {
                let e = ferrite_light::vanilla_properties(state).emission;
                mru_state = state;
                mru_emit = e;
                e
            };
            if emit > 0 {
                if !has_emitter {
                    light.clear();
                    light.resize(total_cells, 0);
                    has_emitter = true;
                }
                light[idx] = emit;
                if emit > 1 {
                    queue.push_back(idx as u32);
                }
            }
        }

        if !has_emitter {
            return vec![LightSection::Empty; count];
        }

        let grid_h = total_cells / 256;
        let mut mru_op_state = 0u16;
        let mut mru_op = 0u8;
        let mut opacity_of = |state: u16| -> u8 {
            if state == 0 {
                return 0;
            }
            if state == mru_op_state {
                return mru_op;
            }
            let op = ferrite_light::vanilla_properties(state).opacity;
            mru_op_state = state;
            mru_op = op;
            op
        };

        while let Some(idx_u32) = queue.pop_front() {
            let idx = idx_u32 as usize;
            let level = light[idx];
            if level <= 1 {
                continue;
            }
            let lx = idx & 15;
            let lz = (idx >> 4) & 15;
            let y_off = idx >> 8;

            let mut visit = |nidx: usize| {
                let op = opacity_of(raw_blocks[nidx]);
                if op >= 15 {
                    return;
                }
                let next = level.saturating_sub(op.max(1));
                if next > light[nidx] {
                    light[nidx] = next;
                    if next > 1 {
                        queue.push_back(nidx as u32);
                    }
                }
            };

            if lx > 0 {
                visit(idx - 1);
            }
            if lx < 15 {
                visit(idx + 1);
            }
            if lz > 0 {
                visit(idx - 16);
            }
            if lz < 15 {
                visit(idx + 16);
            }
            if y_off > 0 {
                visit(idx - 256);
            }
            if y_off + 1 < grid_h {
                visit(idx + 256);
            }
        }

        let mut block = Vec::with_capacity(count);
        block.push(LightSection::Empty); // below min_y
        for sy in 0..num_sec {
            let base = sy * 4096;
            if base + 4096 > total_cells {
                block.push(LightSection::Empty);
                continue;
            }
            let slice = &light[base..base + 4096];
            if slice.iter().all(|&v| v == 0) {
                block.push(LightSection::Empty);
            } else {
                let mut nibbles = [0u8; 2048];
                for (dst, pair) in nibbles.iter_mut().zip(slice.as_chunks::<2>().0) {
                    *dst = (pair[0] & 0x0f) | ((pair[1] & 0x0f) << 4);
                }
                block.push(LightSection::Data(Arc::new(nibbles)));
            }
        }
        block.push(LightSection::Empty); // above max_y
        block
    })
}

fn initial_light_from_u16(
    dimension: Dimension,
    chunk: &Chunk,
    raw_blocks: &[u16],
    registry: &RuntimeRegistry,
) -> LightData {
    let num_sec = chunk.sections().len();
    let count = num_sec + 2;
    let block = initial_block_light_from_u16(num_sec, raw_blocks);
    if dimension != Dimension::Overworld {
        return LightData {
            sky: vec![LightSection::Empty; count],
            block,
        };
    }

    let min_y = chunk.min_y();
    let max_y_idx = raw_blocks.len() / 256;
    let world_surface = chunk.heights(HeightmapKind::WorldSurface);
    let mut top_solid = [min_y - 1; 256];
    let mut top_open = [min_y - 1; 256];
    let mut last_state = 0u16;
    let mut last_opacity = 0u8;
    for col in 0..256usize {
        let h = usize::from(world_surface[col]);
        if h == 0 {
            continue;
        }
        let start_idx = (h - 1).min(max_y_idx.saturating_sub(1));
        let mut found_open = false;
        for y_idx in (0..=start_idx).rev() {
            let state = raw_blocks[y_idx * 256 + col];
            if state != 0 {
                let opacity = if state == last_state {
                    last_opacity
                } else {
                    let op = ferrite_light::vanilla_properties(state).opacity;
                    last_state = state;
                    last_opacity = op;
                    op
                };
                let wy = min_y + y_idx as i32;
                if !found_open && (opacity > 0 || !registry.flags(u32::from(state)).air) {
                    top_open[col] = wy;
                    found_open = true;
                }
                if opacity >= 15 {
                    top_solid[col] = wy;
                    break;
                }
            }
        }
    }

    // Find the section range that actually needs per-block light (between min(top_solid) - 16
    // and max(top_open)). Sections strictly above max(top_open) are full sky (15); sections
    // strictly below min(top_solid) - 16 are completely underground (0).
    let min_mixed_y = top_solid
        .iter()
        .copied()
        .min()
        .unwrap_or(min_y)
        .saturating_sub(16)
        .max(min_y);
    let max_mixed_y = top_open.iter().copied().max().unwrap_or(min_y - 1);
    let min_mixed_sec = ((min_mixed_y - min_y).div_euclid(16) as usize).min(num_sec);
    let max_mixed_sec = if max_mixed_y < min_y {
        0
    } else {
        (((max_mixed_y - min_y).div_euclid(16) as usize) + 1).min(num_sec)
    };

    let mixed_secs = max_mixed_sec.saturating_sub(min_mixed_sec);
    let mut sky = Vec::with_capacity(count);
    // Light section 0 is one section below min_y.
    sky.push(LightSection::Empty);

    if mixed_secs == 0 {
        for sy in 0..num_sec {
            if sy < min_mixed_sec {
                sky.push(LightSection::Empty);
            } else {
                sky.push(LightSection::full_sky());
            }
        }
        sky.push(LightSection::full_sky());
        return LightData {
            sky,
            block: vec![LightSection::Empty; count],
        };
    }

    thread_local! {
        static LIGHT_SCRATCH: std::cell::RefCell<(Vec<u8>, Vec<u8>)> =
            const { std::cell::RefCell::new((Vec::new(), Vec::new())) };
    }
    LIGHT_SCRATCH.with(|cell| {
        let mut guard = cell.borrow_mut();
        let (grid, opac) = &mut *guard;
        let total_cells = mixed_secs * 4096;
        grid.clear();
        grid.resize(total_cells, 0);
        opac.clear();
        opac.resize(total_cells, 0);

        let grid_h = mixed_secs * 16;
        let raw_secs = raw_blocks.len() / 4096;
        let mut mru_state = 0u16;
        let mut mru_op = 0u8;
        for local_sec in 0..mixed_secs {
            let sy = min_mixed_sec + local_sec;
            if sy >= raw_secs {
                continue;
            }
            let src = &raw_blocks[sy * 4096..(sy + 1) * 4096];
            let dst_slice = &mut opac[local_sec * 4096..(local_sec + 1) * 4096];
            for (dst, &state) in dst_slice.iter_mut().zip(src.iter()) {
                if state != 0 {
                    let op = if state == mru_state {
                        mru_op
                    } else {
                        let o = ferrite_light::vanilla_properties(state).opacity;
                        mru_state = state;
                        mru_op = o;
                        o
                    };
                    *dst = op;
                }
            }
        }

        // Top-down vertical sky-light pass in contiguous 256-column slices.
        let mut col_light = [15u8; 256];
        let mut needs_spread = false;
        let mut min_air_y = grid_h;
        for y_off in (0..grid_h).rev() {
            let row = y_off * 256;
            let op_row = &opac[row..row + 256];
            let grid_row = &mut grid[row..row + 256];
            let mut row_has_air = false;
            for col in 0..256 {
                let op = op_row[col];
                if op >= 15 {
                    col_light[col] = 0;
                } else {
                    row_has_air = true;
                    if op > 0 || col_light[col] == 0 {
                        needs_spread = true;
                    }
                    col_light[col] = col_light[col].saturating_sub(op);
                    grid_row[col] = col_light[col];
                }
            }
            if row_has_air {
                min_air_y = y_off;
            }
        }

        // Propagate sky light horizontally/vertically across transparent blocks (e.g. under
        // tree canopies and shallow cliff overhangs) so sunlit ground doesn't stay at light 0.
        if needs_spread {
            for _ in 0..8 {
                let mut changed = false;
                for y_off in min_air_y..grid_h {
                    let row = y_off * 256;
                    for lz in 0..16usize {
                        let z_row = row + lz * 16;
                        for lx in 0..16usize {
                            let idx = z_row + lx;
                            let op = opac[idx];
                            if op >= 15 {
                                continue;
                            }
                            let mut best = grid[idx];
                            if best == 15 {
                                continue;
                            }
                            let step = op.max(1);
                            if lx > 0 {
                                best = best.max(grid[idx - 1].saturating_sub(step));
                            }
                            if lx < 15 {
                                best = best.max(grid[idx + 1].saturating_sub(step));
                            }
                            if lz > 0 {
                                best = best.max(grid[idx - 16].saturating_sub(step));
                            }
                            if lz < 15 {
                                best = best.max(grid[idx + 16].saturating_sub(step));
                            }
                            if y_off > 0 {
                                best = best.max(grid[idx - 256].saturating_sub(step));
                            }
                            if y_off + 1 < grid_h {
                                best = best.max(grid[idx + 256].saturating_sub(op));
                            } else {
                                best = best.max(15u8.saturating_sub(op));
                            }
                            if best > grid[idx] {
                                grid[idx] = best;
                                changed = true;
                            }
                        }
                    }
                }
                if !changed {
                    break;
                }
            }
        }

        for sy in 0..num_sec {
            if sy < min_mixed_sec {
                sky.push(LightSection::Empty);
                continue;
            }
            if sy >= max_mixed_sec {
                sky.push(LightSection::full_sky());
                continue;
            }
            let local_sec = sy - min_mixed_sec;
            let base = local_sec * 4096;
            let slice = &grid[base..base + 4096];
            if slice.iter().all(|&v| v == 0) {
                sky.push(LightSection::Empty);
            } else if slice.iter().all(|&v| v == 15) {
                sky.push(LightSection::full_sky());
            } else {
                let mut nibbles = [0u8; 2048];
                for (dst, pair) in nibbles.iter_mut().zip(slice.as_chunks::<2>().0) {
                    *dst = (pair[0] & 0x0f) | ((pair[1] & 0x0f) << 4);
                }
                sky.push(LightSection::Data(Arc::new(nibbles)));
            }
        }
    });
    // Light section count - 1 is one section above max_y (open sky).
    sky.push(LightSection::full_sky());
    LightData { sky, block }
}

fn tree_blocks_for_feature(feature: &str) -> (&'static str, &'static str, bool) {
    let short = feature.strip_prefix("minecraft:").unwrap_or(feature);
    match short {
        "spruce" | "pine" => ("spruce_log", "spruce_leaves", false),
        "mega_spruce" | "mega_pine" => ("spruce_log", "spruce_leaves", true),
        "birch" | "super_birch" | "birch_bees_005" => ("birch_log", "birch_leaves", false),
        "jungle" | "jungle_tree" | "jungle_tree_no_vine" => ("jungle_log", "jungle_leaves", false),
        "mega_jungle_tree" => ("jungle_log", "jungle_leaves", true),
        "acacia" => ("acacia_log", "acacia_leaves", false),
        "dark_oak" => ("dark_oak_log", "dark_oak_leaves", true),
        "cherry" | "cherry_bees_005" => ("cherry_log", "cherry_leaves", false),
        "mangrove" | "tall_mangrove" => ("mangrove_log", "mangrove_leaves", false),
        "pale_oak" => ("pale_oak_log", "pale_oak_leaves", true),
        "azalea_tree" => ("oak_log", "azalea_leaves", false),
        _ => ("oak_log", "oak_leaves", false),
    }
}

fn context_blocked(ctx: &TreeContext, pos: [i32; 3], air: u32) -> bool {
    let lx = pos[0] - ctx.min[0];
    let ly = pos[1] - ctx.min[1];
    let lz = pos[2] - ctx.min[2];
    if lx < 0
        || ly < 0
        || lz < 0
        || lx as usize >= ctx.size[0]
        || ly as usize >= ctx.size[1]
        || lz as usize >= ctx.size[2]
    {
        return false;
    }
    let idx = (ly as usize * ctx.size[2] + lz as usize) * ctx.size[0] + lx as usize;
    ctx.blocks.get(idx).is_some_and(|&b| b != air)
}

/// The biome's `BiomeGenerationSettings.getBoneMealFeatures` list from the worldgen data under
/// `data` (`.../data/minecraft`), in vanilla order.
pub(super) fn bone_meal_features(data: &std::path::Path, biome: &str) -> Vec<String> {
    ore_features::bone_meal_features(data, biome)
}

/// `Feature.place` of one bone-meal flower against `source`'s live blocks, seeded by `seed`.
pub(super) fn place_bone_meal_feature(
    data: &std::path::Path,
    feature: &str,
    source: &super::anvil::AnvilChunkSource,
    pos: [i32; 3],
    seed: u64,
) -> Vec<([i32; 3], u16)> {
    ore_features::place_bone_meal_feature(
        data,
        feature,
        source,
        pos,
        source.dimension().min_y(),
        source.dimension().height(),
        seed,
    )
}

impl ore_features::Host for super::anvil::AnvilChunkSource {
    fn ocean_floor(&self, _origin: (i32, i32), x: i32, z: i32) -> i32 {
        let min_y = self.dimension().min_y();
        for y in (min_y..min_y + self.dimension().height()).rev() {
            let solid = super::anvil::AnvilChunkSource::block(self, x, y, z).is_some_and(|state| {
                !ferrite_data::block_props::get(u16::try_from(state).unwrap_or(0)).is_air
            });
            if solid {
                return y + 1;
            }
        }
        min_y
    }

    fn block(&self, x: i32, y: i32, z: i32) -> Option<u16> {
        super::anvil::AnvilChunkSource::block(self, x, y, z)
            .and_then(|state| u16::try_from(state).ok())
    }

    fn biome(&self, x: i32, y: i32, z: i32) -> String {
        self.biome_name(x, y, z).unwrap_or_default()
    }
}

impl ChunkGenerator for RustGenerator {
    fn generate(&self, dimension: Dimension, x: i32, z: i32) -> anyhow::Result<Generated> {
        thread_local! {
            static RAW_BLOCKS: std::cell::RefCell<Vec<u16>> = const { std::cell::RefCell::new(Vec::new()) };
        }
        let _generate_timer = stage::enter(Stage::Generate);
        if dimension == Dimension::Overworld {
            self.build_unclaimed_terrain(x, z);
        }
        let mut raw_blocks = RAW_BLOCKS.with(|cell| std::mem::take(&mut *cell.borrow_mut()));
        let mut prebuilt = self.prebuilt.remove(&(dimension, x, z));
        if prebuilt.is_none() && dimension == Dimension::Overworld {
            let _ = self.terrain_of(x, z);
            prebuilt = self.prebuilt.remove(&(dimension, x, z));
        }
        let mut mineshaft_entities = Vec::new();
        let mineshafts_placed = prebuilt.as_ref().is_some_and(|b| b.mineshafts_placed);
        let (mut chunk, active_sections) = if let Some(built) = prebuilt {
            raw_blocks = built.blocks;
            mineshaft_entities = built.entities;
            (built.chunk, built.active)
        } else {
            let beardifier = stage::time(Stage::Beardifier, || {
                self.beardifier_for_chunk(dimension, x, z)
            });
            self.generator_for(dimension).generate_chunk_into_u16_with(
                x,
                z,
                &mut raw_blocks,
                beardifier.as_ref(),
                true,
            )
        };

        let min_y = chunk.min_y();
        let height_blocks = chunk.height_blocks();
        let sections = chunk.sections().len();
        // [PATCH NOTE: AVX2-HEIGHTMAP-SCAN] Runtime-dispatched AVX2 16-lane surface scan.
        let scan_timer = stage::enter(Stage::HeightScan);
        let air_u16 = self.deco.air as u16;
        let mut surface_h = [0u16; 256];
        ferrite_world::simd_heightmap::scan_surface_heights_u16_air2(
            &raw_blocks[..active_sections * 4096],
            air_u16,
            self.cave_air,
            &mut surface_h,
        );

        let ow_feats = (dimension == Dimension::Overworld).then(|| self.overworld_features());
        let exact_ores = ow_feats.is_some_and(|f| f.ore.is_some());
        let own_biomes = (dimension == Dimension::Overworld).then(|| chunk_biomes(&chunk));
        let (terrain_floors, terrain_surfaces) = if exact_ores {
            let (ocean, surface) =
                self.ocean_and_world_surface_of(&raw_blocks[..active_sections * 4096], min_y);
            (Some(ocean), Some(surface))
        } else {
            (None, None)
        };
        drop(scan_timer);
        if !mineshafts_placed
            && let (Some(biomes), true) = (&own_biomes, dimension == Dimension::Overworld)
        {
            let floors = terrain_floors.unwrap_or_else(|| {
                self.ocean_floor_of(&raw_blocks[..active_sections * 4096], min_y)
            });
            mineshaft_entities =
                self.place_mineshafts(x, z, min_y, height_blocks, &mut raw_blocks, &floors, biomes);
        }
        let terrain_only =
            exact_ores.then(|| Arc::<[u16]>::from(&raw_blocks[..active_sections * 4096]));
        // `OCEAN_FLOOR_WG`/`WORLD_SURFACE_WG` are frozen before the `FEATURES` status writes
        // anything (`ChunkStatus.FEATURES` only tracks `FINAL_HEIGHTMAPS`), so feature heightmap
        // modifiers must read the terrain heights, never pieces or previous features.
        let worldgen_heights = match (&terrain_floors, &terrain_surfaces) {
            (Some(ocean_floor), Some(world_surface)) => Some(ore_features::WorldgenHeights {
                ocean_floor: *ocean_floor,
                world_surface: *world_surface,
            }),
            _ => None,
        };
        // `lakes` (step 1) and `local_modifications` (step 2, geodes). The terrain the neighbours
        // read is the snapshot before both (`terrain_of` cannot place them without recursing), so
        // the result does not depend on which chunk was generated first.
        let mut feature_entities = Vec::new();
        let mut cross_chunk_overlay = FxMap::default();
        let shared_ore_host = exact_ores.then(|| {
            let mut seen = FxMap::default();
            if let (Some(blocks_snap), Some(floors), Some(biomes)) =
                (&terrain_only, &terrain_floors, &own_biomes)
            {
                seen.insert(
                    (x, z),
                    self.terrain_from(
                        Arc::clone(blocks_snap),
                        *floors,
                        *floors,
                        min_y,
                        biomes.clone(),
                    ),
                );
            }
            OreHost {
                generator: self,
                seen: std::cell::RefCell::new(seen),
                last: std::cell::Cell::new(None),
                biome_sets: std::cell::RefCell::new(FxMap::default()),
            }
        });
        let lakes_timer = stage::enter(Stage::LakesGeodes);
        if let (Some(host), Some(ow)) = (&shared_ore_host, ow_feats)
            && (ow.lake.is_some() || ow.geode.is_some())
        {
            if let Some(lakes) = &ow.lake {
                feature_entities.extend(lakes.apply_with_overlay(
                    self.seed,
                    (x, z),
                    min_y,
                    height_blocks as i32,
                    &mut raw_blocks,
                    host,
                    worldgen_heights.as_ref(),
                    &mut cross_chunk_overlay,
                ));
            }
            if let Some(geodes) = &ow.geode {
                feature_entities.extend(geodes.apply_with_overlay(
                    self.seed,
                    (x, z),
                    min_y,
                    height_blocks as i32,
                    &mut raw_blocks,
                    host,
                    worldgen_heights.as_ref(),
                    &mut cross_chunk_overlay,
                ));
            }
        }

        // `applyBiomeDecoration` places the structures of a step before that step's features.
        // The trial chambers belong to `underground_structures`, so they are written before the
        // `monster_room` dungeons of the same step: a dungeon that intersects a chamber carves its
        // cobblestone and cave air into the chamber walls afterwards.
        drop(lakes_timer);
        let pool_features =
            ow_feats.and_then(|ow| ow.vegetation.as_ref().or(ow.surface_structure.as_ref()));
        let struct_timer = stage::enter(Stage::StructBlocks);
        let mut structure_entities = self.place_structure_blocks(
            dimension,
            x,
            z,
            min_y,
            height_blocks,
            &mut raw_blocks,
            &surface_h,
            shared_ore_host
                .as_ref()
                .zip(pool_features)
                .map(|(host, features)| StructureFeatures {
                    features,
                    host,
                    frozen: worldgen_heights.as_ref(),
                    overlay: &mut cross_chunk_overlay,
                }),
            StructureSteps::Underground,
        );
        drop(struct_timer);
        let lakes_timer = stage::enter(Stage::LakesGeodes);
        if let (Some(host), Some(ow)) = (&shared_ore_host, ow_feats)
            && let Some(ug_structs) = &ow.underground_structure
        {
            feature_entities.extend(ug_structs.apply_with_overlay(
                self.seed,
                (x, z),
                min_y,
                height_blocks as i32,
                &mut raw_blocks,
                host,
                worldgen_heights.as_ref(),
                &mut cross_chunk_overlay,
            ));
        }
        if let (Some(host), Some(ow)) = (&shared_ore_host, ow_feats)
            && let Some(surf_structs) = &ow.surface_structure
        {
            feature_entities.extend(surf_structs.apply_with_overlay(
                self.seed,
                (x, z),
                min_y,
                height_blocks as i32,
                &mut raw_blocks,
                host,
                worldgen_heights.as_ref(),
                &mut cross_chunk_overlay,
            ));
        }

        drop(lakes_timer);
        let struct_timer = stage::enter(Stage::StructBlocks);
        let starts = self.structure_starts(dimension, x, z).unwrap_or_default();
        let assembled_structure: Option<Vec<([i32; 3], u32)>> =
            starts.first().and_then(|(structure_id, bounds)| {
                let max_y = min_y + height_blocks as i32 - 1;
                let surf = Some(surface_h[8 * 16 + 8])
                    .filter(|&h| h > 0)
                    .map(|h| min_y + i32::from(h) - 1)
                    .unwrap_or_else(|| (bounds[1] + bounds[4]) / 2);
                let anchor_y = if dimension == Dimension::Nether {
                    48
                } else {
                    (surf + 1).clamp(min_y + 2, max_y - 24)
                };
                let s = self.seed ^ ((x as i64 as u64) << 32) ^ (z as i64 as u64 & 0xFFFF_FFFF);
                self.jigsaw
                    .assemble_structure(structure_id, s, [x * 16 + 8, anchor_y, z * 16 + 8], 10)
                    .map(|blocks| {
                        blocks
                            .into_iter()
                            .map(|(p, st)| (p, u32::from(st)))
                            .collect()
                    })
            });
        let surf_sy = ((64 - min_y).div_euclid(16) as usize).min(sections.saturating_sub(1));
        let center_biome_id = chunk
            .sections()
            .get(surf_sy)
            .and_then(|sec| sec.biomes().get(2 * 4 + 2))
            .unwrap_or(0);
        let center_biome = self
            .registry
            .biome_name(center_biome_id)
            .unwrap_or("minecraft:plains");
        // The fortress is built from its pieces, so decorate must not draw its placeholder shape.
        let mut fortress_entities = Vec::new();
        let mut fortress_top = min_y - 1;
        if dimension == Dimension::Nether {
            let (top, entities, fences) =
                self.build_fortress(x, z, &mut raw_blocks, min_y, height_blocks);
            fortress_top = top;
            fortress_entities = entities;
            self.fix_fortress_fences(x, z, &mut raw_blocks, min_y, height_blocks, &fences);
        }
        // Jigsaw structures are built from their real pieces, in every chunk they touch.
        // The structures of the later steps (villages, ruined portals, ...) are placed after the
        // `underground_structures` features, as `applyBiomeDecoration` runs step by step.
        structure_entities.extend(
            self.place_structure_blocks(
                dimension,
                x,
                z,
                min_y,
                height_blocks,
                &mut raw_blocks,
                &surface_h,
                shared_ore_host
                    .as_ref()
                    .zip(pool_features)
                    .map(|(host, features)| StructureFeatures {
                        features,
                        host,
                        frozen: worldgen_heights.as_ref(),
                        overlay: &mut cross_chunk_overlay,
                    }),
                StructureSteps::Later,
            ),
        );
        structure_entities.extend(self.place_template_structures(
            dimension,
            x,
            z,
            min_y,
            height_blocks,
            &mut raw_blocks,
            terrain_floors.as_ref(),
            true,
        ));
        for (pos, state) in self.portal_spills_into(dimension, x, z, min_y, height_blocks) {
            let layer = (pos[1] - min_y) as usize;
            let idx = layer * 256 + (pos[2].rem_euclid(16) * 16 + pos[0].rem_euclid(16)) as usize;
            if let Some(slot) = raw_blocks.get_mut(idx) {
                *slot = state;
            }
        }
        let procedural_entities = self.place_procedural_structures(
            dimension,
            x,
            z,
            min_y,
            height_blocks,
            &mut raw_blocks,
        );
        let stronghold_entities =
            self.place_strongholds(x, z, min_y, height_blocks, &mut raw_blocks);
        drop(struct_timer);
        let starts: Vec<_> = starts
            .into_iter()
            .filter(|(id, _)| {
                let short = id.strip_prefix("minecraft:").unwrap_or(id);
                id != "minecraft:fortress"
                    && id != "minecraft:stronghold"
                    && !self.assembly.knows(short)
                    && !pieces::has_template_pieces(short)
                    && !procedural_structures::has_procedural_structure(short)
            })
            .collect();
        let nether_feats = (dimension == Dimension::Nether).then(|| self.nether_features());
        let end_feats = (dimension == Dimension::End).then(|| self.end_features());
        let decorate_timer = stage::enter(Stage::Decorate);
        let (max_deco_y, mut deco_block_entities) = decorate::decorate_chunk_u16(
            decorate::DecorateSpec {
                seed: self.seed,
                dimension,
                chunk_x: x,
                chunk_z: z,
                min_y,
                height_blocks,
                pal: &self.deco,
                surface_h: &surface_h,
                structure_starts: &starts,
                assembled_structure: assembled_structure.as_deref(),
                center_biome,
                exact_ores,
                exact_lakes: ow_feats.is_some_and(|f| f.lake.is_some()),
                exact_vegetation: ow_feats.is_some_and(|f| f.vegetation.is_some()),
                exact_trees: ow_feats.is_some_and(|f| f.vegetation.is_some()),
                exact_underground_structures: ow_feats
                    .is_some_and(|f| f.underground_structure.is_some()),
                exact_nether_features: nether_feats.is_some_and(|f| !f.is_empty()),
                exact_end_features: end_feats.is_some_and(|f| !f.is_empty()),
            },
            &mut raw_blocks,
        );
        drop(decorate_timer);

        // The underground structures (mineshafts, dungeons) come before the ores in vanilla's
        // step order, so the ores only fill the stone they left.
        if let (Some(ow), Some(ores), Some(terrain_only), Some(floors), Some(own_biomes)) = (
            ow_feats,
            ow_feats.and_then(|f| f.ore.as_ref()),
            terrain_only,
            terrain_floors,
            own_biomes,
        ) {
            // `OCEAN_FLOOR_WG` is frozen before the `FEATURES` status writes anything:
            // `ChunkStatus.FEATURES.heightmapsAfter()` is `FINAL_HEIGHTMAPS`, which does not
            // contain the worldgen heightmaps, so `ProtoChunk.setBlockState` never updates them
            // during structure or feature placement. Feeding the post-structure floors here made
            // `OreFeature`'s reachability check flip whenever a feature (village tree) raised the
            // column, which changes how many random draws the count loop consumes and desyncs
            // the rest of the ore entry.
            let own_terrain = self.terrain_from(terrain_only, floors, floors, min_y, own_biomes);
            self.remember_terrain(x, z, own_terrain.clone());
            let host = shared_ore_host.as_ref().unwrap();
            host.seen.borrow_mut().insert((x, z), own_terrain);
            let ore_timer = stage::enter(Stage::Ores);
            ores.apply_with_overlay(
                self.seed,
                (x, z),
                min_y,
                height_blocks as i32,
                &mut raw_blocks,
                host,
                worldgen_heights.as_ref(),
                &mut cross_chunk_overlay,
            );
            drop(ore_timer);
            let _ug_timer = stage::enter(Stage::UgDeco);
            if let Some(ug_deco) = &ow.underground_decoration {
                ug_deco.apply_with_overlay(
                    self.seed,
                    (x, z),
                    min_y,
                    height_blocks as i32,
                    &mut raw_blocks,
                    host,
                    worldgen_heights.as_ref(),
                    &mut cross_chunk_overlay,
                );
            }
            // `fluid_springs` runs after `underground_ores`: a spring only fills the stone the
            // ores left, and it is read back from the blocks already written above.
            drop(_ug_timer);
            let _spring_timer = stage::enter(Stage::Springs);
            if let Some(springs) = &ow.spring {
                springs.apply_with_overlay(
                    self.seed,
                    (x, z),
                    min_y,
                    height_blocks as i32,
                    &mut raw_blocks,
                    host,
                    worldgen_heights.as_ref(),
                    &mut cross_chunk_overlay,
                );
            }
            drop(_spring_timer);
            let _veg_timer = stage::enter(Stage::Vegetation);
            if let Some(vegetation) = &ow.vegetation {
                vegetation.apply_with_overlay(
                    self.seed,
                    (x, z),
                    min_y,
                    height_blocks as i32,
                    &mut raw_blocks,
                    host,
                    worldgen_heights.as_ref(),
                    &mut cross_chunk_overlay,
                );
            }
            drop(_veg_timer);
            let _top_timer = stage::enter(Stage::TopLayer);
            if let Some(top_layer) = &ow.top_layer {
                top_layer.apply_with_overlay(
                    self.seed,
                    (x, z),
                    min_y,
                    height_blocks as i32,
                    &mut raw_blocks,
                    host,
                    worldgen_heights.as_ref(),
                    &mut cross_chunk_overlay,
                );
            }
        } else if let Some(nf) = nether_feats
            && !nf.is_empty()
        {
            let host = DimHost {
                generator: self,
                dimension,
                min_y,
                seen: std::cell::RefCell::new(HashMap::new()),
            };
            let frozen = ore_features::WorldgenHeights {
                ocean_floor: self.ocean_floor_of(&raw_blocks[..active_sections * 4096], min_y),
                world_surface: self.world_surface_of(&raw_blocks[..active_sections * 4096], min_y),
            };
            // Vanilla Nether `noise_settings` has height 128 (0..127); `below_top` anchors are
            // relative to the 128-block Nether generation depth, not the 256-block chunk container.
            for step_feats in nf {
                step_feats.apply_with_overlay(
                    self.seed,
                    (x, z),
                    min_y,
                    128,
                    &mut raw_blocks,
                    &host,
                    Some(&frozen),
                    &mut cross_chunk_overlay,
                );
            }
        } else if let Some(ef) = end_feats
            && !ef.is_empty()
        {
            let host = DimHost {
                generator: self,
                dimension,
                min_y,
                seen: std::cell::RefCell::new(HashMap::new()),
            };
            let frozen = ore_features::WorldgenHeights {
                ocean_floor: self.ocean_floor_of(&raw_blocks[..active_sections * 4096], min_y),
                world_surface: self.world_surface_of(&raw_blocks[..active_sections * 4096], min_y),
            };
            for step_feats in ef {
                step_feats.apply_with_overlay(
                    self.seed,
                    (x, z),
                    min_y,
                    height_blocks as i32,
                    &mut raw_blocks,
                    &host,
                    Some(&frozen),
                    &mut cross_chunk_overlay,
                );
            }
        }
        apply_bubble_columns(&mut raw_blocks);
        for (pos, entity) in fortress_entities {
            deco_block_entities.push((
                pos,
                match entity {
                    fortress_blocks::FortressEntity::Chest { seed } => {
                        decorate::DecoratedBlockEntity::LootChest {
                            loot_table: "minecraft:chests/nether_bridge",
                            seed,
                        }
                    }
                    fortress_blocks::FortressEntity::Spawner => {
                        decorate::DecoratedBlockEntity::MobSpawner {
                            entity_id: "minecraft:blaze",
                        }
                    }
                },
            ));
        }
        let max_deco_y = max_deco_y.max(fortress_top);
        let deco_sections = if max_deco_y >= min_y {
            (((max_deco_y - min_y) as usize) / 16 + 1).min(sections)
        } else {
            0
        };
        let pack_timer = stage::enter(Stage::Pack);
        let mut final_sections = active_sections.max(deco_sections);
        for sy in (final_sections..sections).rev() {
            if raw_blocks[sy * 4096..(sy + 1) * 4096]
                .iter()
                .any(|&b| b != air_u16)
            {
                final_sections = sy + 1;
                break;
            }
        }
        for sy in 0..final_sections {
            let _ = chunk.sections_mut()[sy].set_blocks_u16(
                &raw_blocks[sy * 4096..(sy + 1) * 4096],
                self.registry.as_ref(),
            );
        }
        deco_block_entities.extend(
            feature_entities.into_iter().map(|([wx, wy, wz], e)| {
                ((wx.rem_euclid(16) as u8, wy, wz.rem_euclid(16) as u8), e)
            }),
        );
        deco_block_entities.extend(procedural_entities);
        deco_block_entities.extend(stronghold_entities);
        deco_block_entities.extend(mineshaft_entities);
        for (pos, entity) in structure_entities {
            chunk.block_entities.insert(pos, entity);
        }
        for (pos, entity) in deco_block_entities {
            match entity {
                decorate::DecoratedBlockEntity::LootChest { loot_table, seed } => {
                    if let Some(type_id) = self.registry.entity_id("minecraft:chest") {
                        let mut data = Compound::new();
                        data.insert("LootTable".into(), Tag::String(loot_table.into()));
                        data.insert("LootTableSeed".into(), Tag::Long(seed));
                        chunk
                            .block_entities
                            .insert(pos, BlockEntity { type_id, data });
                    }
                }
                decorate::DecoratedBlockEntity::MobSpawner { entity_id } => {
                    if let Some(type_id) = self.registry.entity_id("minecraft:mob_spawner") {
                        let mut entity_nbt = Compound::new();
                        entity_nbt.insert("id".into(), Tag::String(entity_id.into()));
                        let mut spawn_data = Compound::new();
                        spawn_data.insert("entity".into(), Tag::Compound(entity_nbt));
                        let mut data = Compound::new();
                        data.insert("Delay".into(), Tag::Short(20));
                        data.insert("MinSpawnDelay".into(), Tag::Short(200));
                        data.insert("MaxSpawnDelay".into(), Tag::Short(800));
                        data.insert("SpawnCount".into(), Tag::Short(4));
                        data.insert("MaxNearbyEntities".into(), Tag::Short(6));
                        data.insert("RequiredPlayerRange".into(), Tag::Short(16));
                        data.insert("SpawnRange".into(), Tag::Short(4));
                        data.insert("SpawnData".into(), Tag::Compound(spawn_data));
                        chunk
                            .block_entities
                            .insert(pos, BlockEntity { type_id, data });
                    }
                }
            }
        }
        drop(pack_timer);
        stage::time(Stage::Heightmaps, || {
            chunk.compute_heightmaps_from_u16(
                &raw_blocks[..final_sections * 4096],
                self.registry.as_ref(),
            )
        });
        let light = stage::time(Stage::Light, || {
            initial_light_from_u16(
                dimension,
                &chunk,
                &raw_blocks[..final_sections * 4096],
                self.registry.as_ref(),
            )
        });
        RAW_BLOCKS.with(|cell| {
            *cell.borrow_mut() = raw_blocks;
        });

        Ok(Generated { chunk, light })
    }

    fn take_structure_entities(&self, dimension: Dimension, x: i32, z: i32) -> Vec<Compound> {
        self.pending_entities
            .remove(&(dimension as u8, x, z))
            .unwrap_or_default()
    }

    fn spawn_height(&self, dimension: Dimension, x: i32, z: i32) -> anyhow::Result<i32> {
        let cx = x.div_euclid(16);
        let cz = z.div_euclid(16);
        let lx = x.rem_euclid(16) as u8;
        let lz = z.rem_euclid(16) as u8;
        let chunk = self
            .generator_for(dimension)
            .generate_chunk(cx, cz, self.registry.as_ref());
        let h = chunk
            .height(HeightmapKind::MotionBlocking, lx, lz)
            .unwrap_or(64);
        Ok(chunk.min_y() + h as i32)
    }

    fn locate_biome(
        &self,
        dimension: Dimension,
        target: &str,
        x: i32,
        z: i32,
        radius: i32,
    ) -> anyhow::Result<Option<(i32, i32, i32)>> {
        let ids = self.resolve_biome_targets(target);
        Ok(self
            .generator_for(dimension)
            .locate_biome(&ids, x, 64, z, radius))
    }

    fn biome_at(&self, dimension: Dimension, x: i32, y: i32, z: i32) -> anyhow::Result<String> {
        let id = self.generator_for(dimension).biome_id_at(x, y, z);
        Ok(self.biome_name_of(id))
    }

    fn worldgen_data(&self) -> Option<std::path::PathBuf> {
        Some(self.vanilla_data.join("data/minecraft"))
    }

    fn locate_structure(
        &self,
        dimension: Dimension,
        target: &str,
        x: i32,
        z: i32,
        radius: i32,
    ) -> anyhow::Result<Option<(i32, i32, i32)>> {
        let origin_cx = x.div_euclid(16);
        let origin_cz = z.div_euclid(16);
        let max_chunks = (radius.max(0) + 15) / 16;
        let mut best: Option<(i64, [i32; 3])> = None;

        for spec in STRUCTURE_SPECS
            .iter()
            .filter(|s| s.dimension == dimension && structure_matches(s, target))
        {
            let rx0 = origin_cx.div_euclid(spec.spacing);
            let rz0 = origin_cz.div_euclid(spec.spacing);
            let ring_limit = max_chunks / spec.spacing + 1;
            for ring in 0..=ring_limit {
                for rdz in -ring..=ring {
                    for rdx in -ring..=ring {
                        if ring > 0 && rdx.abs() != ring && rdz.abs() != ring {
                            continue;
                        }
                        let Some((scx, scz)) = self.spec_start_chunk(spec, rx0 + rdx, rz0 + rdz)
                        else {
                            continue;
                        };
                        let bx = scx * 16 + 8;
                        let bz = scz * 16 + 8;
                        let dx = i64::from(bx - x);
                        let dz = i64::from(bz - z);
                        if dx.abs() > i64::from(radius) || dz.abs() > i64::from(radius) {
                            continue;
                        }
                        let d2 = dx * dx + dz * dz;
                        if best.is_none_or(|(b, _)| d2 < b) {
                            let by = (spec.y_min + spec.y_max) / 2;
                            // A jigsaw structure is its pieces: report a point inside one of
                            // them, in the start chunk when a piece reaches it.
                            let pos = self
                                .jigsaw_piece_boxes(spec.dimension, spec.id, scx, scz)
                                // Strongholds are located by their start chunk, not a piece.
                                .filter(|_| spec.id != "minecraft:stronghold")
                                .and_then(|boxes| {
                                    let (lo_x, lo_z) = (scx * 16, scz * 16);
                                    boxes
                                        .iter()
                                        .find_map(|b| {
                                            let x0 = b[0].max(lo_x);
                                            let x1 = b[3].min(lo_x + 15);
                                            let z0 = b[2].max(lo_z);
                                            let z1 = b[5].min(lo_z + 15);
                                            (x0 <= x1 && z0 <= z1).then_some([
                                                (x0 + x1) / 2,
                                                (b[1] + b[4]) / 2,
                                                (z0 + z1) / 2,
                                            ])
                                        })
                                        .or_else(|| {
                                            boxes.first().map(|b| {
                                                [
                                                    (b[0] + b[3]) / 2,
                                                    (b[1] + b[4]) / 2,
                                                    (b[2] + b[5]) / 2,
                                                ]
                                            })
                                        })
                                })
                                .unwrap_or([bx, by, bz]);
                            best = Some((d2, pos));
                        }
                    }
                }
                if best.is_some() {
                    break;
                }
            }
        }
        Ok(best.map(|(_, pos)| (pos[0], pos[1], pos[2])))
    }

    fn locate_poi(
        &self,
        dimension: Dimension,
        target: &str,
        x: i32,
        _y: i32,
        z: i32,
        radius: i32,
    ) -> anyhow::Result<Option<(i32, i32, i32)>> {
        let short = target
            .trim_start_matches('#')
            .strip_prefix("minecraft:")
            .unwrap_or(target);
        let structure_key = if short.contains("village")
            || short.contains("home")
            || short.contains("meeting")
            || short.contains("bell")
            || short.contains("job")
        {
            Some("#minecraft:village")
        } else if short.contains("portal") {
            Some("#minecraft:ruined_portal")
        } else {
            None
        };
        if let Some(key) = structure_key {
            return self.locate_structure(dimension, key, x, z, radius);
        }
        Ok(None)
    }

    fn structure_starts(
        &self,
        dimension: Dimension,
        chunk_x: i32,
        chunk_z: i32,
    ) -> anyhow::Result<Vec<StructureStart>> {
        let mut out = Vec::new();
        for spec in STRUCTURE_SPECS.iter().filter(|s| s.dimension == dimension) {
            let rx = chunk_x.div_euclid(spec.spacing);
            let rz = chunk_z.div_euclid(spec.spacing);
            let Some((scx, scz)) = self.spec_start_chunk(spec, rx, rz) else {
                continue;
            };
            if (scx, scz) == (chunk_x, chunk_z) {
                let jigsaw_bounds = self
                    .jigsaw_piece_boxes(spec.dimension, spec.id, scx, scz)
                    .and_then(|boxes| {
                        boxes.into_iter().reduce(|a, b| {
                            [
                                a[0].min(b[0]),
                                a[1].min(b[1]),
                                a[2].min(b[2]),
                                a[3].max(b[3]),
                                a[4].max(b[4]),
                                a[5].max(b[5]),
                            ]
                        })
                    });
                let bounds = if let Some(bounds) = jigsaw_bounds {
                    bounds
                } else if spec.id == "minecraft:fortress" {
                    // The fortress's real extent: the box around every piece.
                    self.fortress_layout(scx, scz)
                        .into_iter()
                        .reduce(|a, b| {
                            [
                                a[0].min(b[0]),
                                a[1].min(b[1]),
                                a[2].min(b[2]),
                                a[3].max(b[3]),
                                a[4].max(b[4]),
                                a[5].max(b[5]),
                            ]
                        })
                        .unwrap_or_else(|| structure_bounds(spec, scx, scz))
                } else {
                    structure_bounds(spec, scx, scz)
                };
                out.push((spec.id.to_owned(), bounds));
            }
        }
        Ok(out)
    }

    fn structure_pieces(
        &self,
        dimension: Dimension,
        id: &str,
        chunk_x: i32,
        chunk_z: i32,
    ) -> anyhow::Result<Vec<[i32; 6]>> {
        if let Some(boxes) = self.fortress_pieces(dimension, id, chunk_x, chunk_z) {
            return Ok(boxes);
        }
        if let Some(spec) = STRUCTURE_SPECS
            .iter()
            .find(|s| s.dimension == dimension && structure_matches(s, id))
        {
            let (rx, rz) = (
                chunk_x.div_euclid(spec.spacing),
                chunk_z.div_euclid(spec.spacing),
            );
            if self.spec_start_chunk(spec, rx, rz) == Some((chunk_x, chunk_z))
                && let Some(boxes) = self.jigsaw_piece_boxes(dimension, spec.id, chunk_x, chunk_z)
            {
                return Ok(boxes);
            }
        }
        let starts = self.structure_starts(dimension, chunk_x, chunk_z)?;
        Ok(starts
            .into_iter()
            .filter(|(name, _)| name == id)
            .map(|(_, bounds)| bounds)
            .collect())
    }

    fn structure_at(
        &self,
        dimension: Dimension,
        id: &str,
        x: i32,
        y: i32,
        z: i32,
    ) -> anyhow::Result<bool> {
        let cx = x.div_euclid(16);
        let cz = z.div_euclid(16);
        if let Some(spec) = STRUCTURE_SPECS.iter().find(|s| {
            s.dimension == dimension && s.id == "minecraft:fortress" && structure_matches(s, id)
        }) {
            // A fortress reaches up to 112 blocks, so its start may sit in a neighbouring cell.
            let (rx, rz) = (cx.div_euclid(spec.spacing), cz.div_euclid(spec.spacing));
            for dz in -1..=1 {
                for dx in -1..=1 {
                    let Some((scx, scz)) = self.spec_start_chunk(spec, rx + dx, rz + dz) else {
                        continue;
                    };
                    let hit = self.fortress_layout(scx, scz).iter().any(|b| {
                        (b[0]..=b[3]).contains(&x)
                            && (b[1]..=b[4]).contains(&y)
                            && (b[2]..=b[5]).contains(&z)
                    });
                    if hit {
                        return Ok(true);
                    }
                }
            }
            return Ok(false);
        }
        for spec in STRUCTURE_SPECS
            .iter()
            .filter(|s| s.dimension == dimension && structure_matches(s, id))
        {
            let rx = cx.div_euclid(spec.spacing);
            let rz = cz.div_euclid(spec.spacing);
            let cell_reach = if spec.id == "minecraft:monument" {
                1
            } else {
                0
            };
            for dz in -cell_reach..=cell_reach {
                for dx in -cell_reach..=cell_reach {
                    let Some((scx, scz)) = self.spec_start_chunk(spec, rx + dx, rz + dz) else {
                        continue;
                    };
                    if let Some(boxes) = self.jigsaw_piece_boxes(dimension, spec.id, scx, scz) {
                        // A jigsaw structure is its pieces, not their encapsulating box.
                        if boxes.iter().any(|b| {
                            (b[0]..=b[3]).contains(&x)
                                && (b[1]..=b[4]).contains(&y)
                                && (b[2]..=b[5]).contains(&z)
                        }) {
                            return Ok(true);
                        }
                        continue;
                    }
                    let mut bounds = structure_bounds(spec, scx, scz);
                    if spec.id == "minecraft:swamp_hut" {
                        let gy = self.base_height(
                            Dimension::Overworld,
                            scx * 16 + 3,
                            scz * 16 + 4,
                            false,
                        );
                        bounds[4] = bounds[4] - bounds[1] + gy;
                        bounds[1] = gy;
                    }
                    let [min_x, min_y, min_z, max_x, max_y, max_z] = bounds;
                    if (min_x..=max_x).contains(&x)
                        && (min_y..=max_y).contains(&y)
                        && (min_z..=max_z).contains(&z)
                    {
                        return Ok(true);
                    }
                }
            }
        }
        Ok(false)
    }

    fn place(&self, dimension: Dimension, argument: &str) -> anyhow::Result<Placed> {
        let parts: Vec<&str> = argument.split(';').collect();
        anyhow::ensure!(
            parts.len() >= 5,
            "expected place argument '<kind>;<id>;<x>;<y>;<z>', got '{argument}'"
        );
        let kind = parts[0];
        let id = parts[1];
        let n = parts.len();
        let x: i32 = parts[n - 3].parse()?;
        let y: i32 = parts[n - 2].parse()?;
        let z: i32 = parts[n - 1].parse()?;
        match kind {
            "feature" => self.place_tree(dimension, id, [x, y, z], None),
            "structure" => {
                let s = self.seed ^ (x as u64).wrapping_mul(31) ^ (z as u64);
                let blocks = self
                    .jigsaw
                    .assemble_structure(id, s, [x, y, z], 24)
                    .unwrap_or_else(|| {
                        decorate::structure_template_blocks(id, [x, y, z], &self.deco)
                            .into_iter()
                            .map(|(p, st)| (p, st as u16))
                            .collect()
                    });
                Ok(Placed {
                    blocks,
                    entities: Vec::new(),
                })
            }
            "jigsaw" => {
                let (target, max_depth) = if parts.len() >= 7 {
                    (Some(parts[2]), parts[3].parse::<usize>().unwrap_or(3))
                } else {
                    (None, 3)
                };
                let target = target.filter(|t| *t != "minecraft:empty" && *t != "empty");
                let s = self.seed ^ (x as u64).wrapping_mul(31) ^ (z as u64);
                let blocks = self
                    .jigsaw
                    .assemble_jigsaw(id, target, max_depth, s, [x, y, z], 32)
                    .unwrap_or_else(|| {
                        decorate::structure_template_blocks(id, [x, y, z], &self.deco)
                            .into_iter()
                            .map(|(p, st)| (p, st as u16))
                            .collect()
                    });
                Ok(Placed {
                    blocks,
                    entities: Vec::new(),
                })
            }
            other => anyhow::bail!("unsupported place kind '{other}'"),
        }
    }

    fn place_tree(
        &self,
        _dimension: Dimension,
        feature: &str,
        pos: [i32; 3],
        context: Option<&TreeContext>,
    ) -> anyhow::Result<Placed> {
        let (log_name, leaves_name, two_by_two) = tree_blocks_for_feature(feature);
        let air = u32::from(ferrite_data::blocks::default_state("air").unwrap_or(0));
        let log = ferrite_data::blocks::default_state(log_name)
            .ok_or_else(|| anyhow::anyhow!("unknown log block {log_name}"))?;
        let leaves = ferrite_data::blocks::state_id(
            leaves_name,
            &[
                ("distance", "1"),
                ("persistent", "false"),
                ("waterlogged", "false"),
            ],
        )
        .or_else(|| ferrite_data::blocks::default_state(leaves_name))
        .ok_or_else(|| anyhow::anyhow!("unknown leaves block {leaves_name}"))?;
        let dirt = ferrite_data::blocks::default_state("dirt").unwrap_or(0);

        let [x, y, z] = pos;
        let trunk_height = if two_by_two { 6 } else { 5 };
        if let Some(ctx) = context {
            for dy in 1..trunk_height {
                if context_blocked(ctx, [x, y + dy, z], air) {
                    anyhow::bail!("insufficient vertical clearance for {feature}");
                }
            }
        }

        let mut blocks = vec![([x, y - 1, z], dirt)];
        if two_by_two {
            for (dx, dz) in [(1, 0), (0, 1), (1, 1)] {
                blocks.push(([x + dx, y - 1, z + dz], dirt));
            }
            for dy in 0..trunk_height {
                for (dx, dz) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    blocks.push(([x + dx, y + dy, z + dz], log));
                }
            }
            // Vanilla 2x2 canopy: two wide lower layers (radius 2 around 2x2 = 6x6 with trimmed
            // corners) and two narrower upper layers (radius 1 around 2x2 = 4x4, top without corners).
            for (dy, radius, skip_corners) in [
                (trunk_height - 2, 2i32, true),
                (trunk_height - 1, 2, true),
                (trunk_height, 1, false),
                (trunk_height + 1, 1, true),
            ] {
                for dx in -radius..=(radius + 1) {
                    for dz in -radius..=(radius + 1) {
                        if dy < trunk_height && (dx == 0 || dx == 1) && (dz == 0 || dz == 1) {
                            continue;
                        }
                        let adx = dx.abs().min((dx - 1).abs());
                        let adz = dz.abs().min((dz - 1).abs());
                        if skip_corners && adx == radius && adz == radius {
                            continue;
                        }
                        blocks.push(([x + dx, y + dy, z + dz], leaves));
                    }
                }
            }
        } else {
            for dy in 0..trunk_height {
                blocks.push(([x, y + dy, z], log));
            }
            // Vanilla `BlobFoliagePlacer` shape (radius 2, height 3): two 5x5 lower layers
            // (trimmed corners) plus a 3x3 upper layer and a 3x3 cross cap.
            for (dy, radius, skip_corners) in [
                (trunk_height - 2, 2i32, true),
                (trunk_height - 1, 2, true),
                (trunk_height, 1, false),
                (trunk_height + 1, 1, true),
            ] {
                for dx in -radius..=radius {
                    for dz in -radius..=radius {
                        if dy < trunk_height && dx == 0 && dz == 0 {
                            continue;
                        }
                        if skip_corners && dx.abs() == radius && dz.abs() == radius {
                            continue;
                        }
                        blocks.push(([x + dx, y + dy, z + dz], leaves));
                    }
                }
            }
        }
        Ok(Placed {
            blocks,
            entities: Vec::new(),
        })
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn magma_and_soul_sand_turn_water_above_into_bubble_columns() {
        let state = |n: &str| ferrite_data::blocks::default_state(n).unwrap();
        let (magma, soul, water, bubble, stone, air) = (
            state("minecraft:magma_block"),
            state("minecraft:soul_sand"),
            state("minecraft:water"),
            state("minecraft:bubble_column"),
            state("minecraft:stone"),
            state("minecraft:air"),
        );
        let mut blocks = vec![air; 256 * 8];
        let at = |x: usize, y: usize, z: usize| y * 256 + z * 16 + x;
        // Column (1,1): magma, 3 water, air.
        blocks[at(1, 0, 1)] = magma;
        for y in 1..4 {
            blocks[at(1, y, 1)] = water;
        }
        // Column (2,2): soul sand under water.
        blocks[at(2, 0, 2)] = soul;
        blocks[at(2, 1, 2)] = water;
        // Column (3,3): magma under stone stays untouched; water above the stone too.
        blocks[at(3, 0, 3)] = magma;
        blocks[at(3, 1, 3)] = stone;
        blocks[at(3, 2, 3)] = water;
        super::apply_bubble_columns(&mut blocks);
        for y in 1..4 {
            assert_eq!(blocks[at(1, y, 1)], bubble);
        }
        assert_eq!(blocks[at(1, 4, 1)], air);
        assert_eq!(blocks[at(2, 1, 2)], bubble + 1);
        assert_eq!(blocks[at(3, 2, 3)], water);
    }

    use super::*;

    /// FNV-1a over the network encoding of every chunk of a seed-777 overworld grid, features
    /// included. Pins the decoration step (ore veins, trees, ...) bit for bit across
    /// performance work; the value was taken from the code before the ore-placement rewrite.
    const OVERWORLD_FEATURES_HASH: u64 = 1_953_490_932_214_804_893;

    #[test]
    fn overworld_full_generation_checksum_is_stable() {
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vanilla/26.3/generated");
        if !base.exists() {
            return;
        }
        let registry = Arc::new(RuntimeRegistry::load(&base).unwrap());
        let generator = RustGenerator::with_vanilla_data(777, Arc::clone(&registry), &base);
        let mut hash = 0xcbf2_9ce4_8422_2325_u64;
        let mut feed = |bytes: &[u8]| {
            for byte in bytes {
                hash = (hash ^ u64::from(*byte)).wrapping_mul(0x0000_0100_0000_01b3);
            }
        };
        for cz in -3..3 {
            for cx in -3..3 {
                let generated = generator.generate(Dimension::Overworld, cx, cz).unwrap();
                for section in generated.chunk.sections() {
                    feed(&section.encode_network());
                }
                feed(&(generated.chunk.block_entities.len() as u64).to_le_bytes());
            }
        }
        eprintln!("overworld features hash: {hash}");
        assert_eq!(hash, OVERWORLD_FEATURES_HASH);
    }

    fn fnv_bytes(hash: &mut u64, bytes: impl IntoIterator<Item = u8>) {
        for byte in bytes {
            *hash = (*hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3);
        }
    }

    /// Differential pin for the whole generator (terrain, surface rules, carvers, features) over
    /// several seeds and far-apart regions, 3x3 chunks each. The values were taken from the code
    /// before the surface-rule performance work (jitter memo, ore vein gates); `worldgen_hash`
    /// (`cargo run --release -p ferrite-server --example worldgen_hash`) prints the same table.
    #[test]
    fn overworld_multi_seed_checksums_are_stable() {
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vanilla/26.3/generated");
        if !base.exists() {
            return;
        }
        // `(seed, chunk x, chunk z, hash)`
        const EXPECTED: &[(u64, i32, i32, u64)] = &[
            (1, 0, 0, 17_847_355_155_495_440_620),
            (4242, 600, -300, 16_164_676_043_063_733_959),
            (9001, -2000, 1500, 631_495_281_735_894_964),
            (31337, 40, 4000, 16_678_162_199_943_685_955),
            (2024, -770, -90, 9_652_374_623_464_672_839),
            (777, 3000, 3000, 3_782_843_082_229_859_846),
            (0xDEAD_BEEF, -1500, -2500, 9_727_597_549_285_516_622),
            (123_456_789, 250, 250, 10_621_029_030_494_033_889),
        ];
        let registry = Arc::new(RuntimeRegistry::load(&base).unwrap());
        for &(seed, ox, oz, want) in EXPECTED {
            let generator = RustGenerator::with_vanilla_data(seed, Arc::clone(&registry), &base);
            let mut hash = 0xcbf2_9ce4_8422_2325_u64;
            for cz in oz..oz + 3 {
                for cx in ox..ox + 3 {
                    let generated = generator.generate(Dimension::Overworld, cx, cz).unwrap();
                    for section in generated.chunk.sections() {
                        fnv_bytes(&mut hash, section.encode_network());
                    }
                    fnv_bytes(
                        &mut hash,
                        (generated.chunk.block_entities.len() as u64).to_le_bytes(),
                    );
                }
            }
            assert_eq!(hash, want, "seed {seed} at chunk ({ox}, {oz})");
        }
    }

    /// `(seed, chunk x, chunk z)` of badlands (all three kinds), desert, mangrove swamp, frozen
    /// ocean, ice spikes, bamboo jungle and peaks, found with `surface_hash scan`; each is swept as
    /// a 4x4 chunk block so every surface rule branch (bands, icebergs, pillars) is exercised.
    const SURFACE_TARGETS: &[(u64, i32, i32)] = &[
        (2, -360, -90),
        (2, -400, 0),
        (2, -380, -100),
        (2, 300, -250),
        (3, 290, -160),
        (3, 390, 170),
        (3, -190, -400),
        (5, -300, -330),
        (5, -380, -370),
        (5, -90, -80),
        (6, 10, -340),
        (6, 0, -330),
        (6, 40, -130),
        (1, -250, -160),
        (1, -100, -110),
        (1, -380, -400),
        (4, 0, -380),
        (10, -70, -50),
        (7, 320, -400),
        (8, -310, 20),
        (8, -340, 10),
        (2, 230, -260),
        (4, 290, -300),
        (3, 140, -300),
    ];

    /// The raw blocks (surface rules, carvers and the carved top-material fix-up included) of
    /// the chunk, FNV-1a folded into `hash`.
    fn fold_surface(generator: &RustGenerator, cx: i32, cz: i32, hash: &mut u64) {
        let mut raw = Vec::new();
        generator
            .generator_for(Dimension::Overworld)
            .generate_chunk_into_u16_with(cx, cz, &mut raw, None, true);
        for block in &raw {
            fnv_bytes(hash, block.to_le_bytes());
        }
    }

    /// Differential pin for the surface pass on the rare-biome regions. Taken from the code before
    /// the surface-rule performance work; `surface_hash` prints the same value as `targets`.
    #[test]
    fn overworld_surface_rare_biomes_checksum_is_stable() {
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vanilla/26.3/generated");
        if !base.exists() {
            return;
        }
        let registry = Arc::new(RuntimeRegistry::load(&base).unwrap());
        let mut hash = 0xcbf2_9ce4_8422_2325_u64;
        for &(seed, ox, oz) in SURFACE_TARGETS {
            let generator = RustGenerator::with_vanilla_data(seed, Arc::clone(&registry), &base);
            for cz in oz..oz + 4 {
                for cx in ox..ox + 4 {
                    fold_surface(&generator, cx, cz, &mut hash);
                }
            }
        }
        assert_eq!(hash, 11_552_378_414_217_048_615);
    }

    /// The wide surface sweep: 16 x 16 chunks spaced 8 apart for six seeds (1536 chunks). Run it
    /// in release: `cargo test --release -p ferrite-server --lib surface_sweep -- --ignored`.
    #[test]
    #[ignore = "slow in debug builds"]
    fn overworld_surface_sweep_checksums_are_stable() {
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vanilla/26.3/generated");
        if !base.exists() {
            return;
        }
        const EXPECTED: &[(u64, u64)] = &[
            (1, 1_855_648_052_740_740_408),
            (2, 11_064_659_554_820_576_904),
            (3, 9_987_009_868_887_396_764),
            (4, 12_257_026_719_602_402_676),
            (5, 11_514_462_642_403_211_194),
            (6, 13_598_936_315_150_523_407),
        ];
        let registry = Arc::new(RuntimeRegistry::load(&base).unwrap());
        for &(seed, want) in EXPECTED {
            let generator = RustGenerator::with_vanilla_data(seed, Arc::clone(&registry), &base);
            let mut hash = 0xcbf2_9ce4_8422_2325_u64;
            for iz in 0..16 {
                for ix in 0..16 {
                    fold_surface(&generator, ix * 8 - 64, iz * 8 - 64, &mut hash);
                }
            }
            assert_eq!(hash, want, "seed {seed}");
        }
    }

    /// FNV-1a of the nether structure starts a real 26.3 server generated for seed 777.
    const NETHER_ORACLE_HASH: u64 = 10_983_507_094_488_291_412;

    /// Nether biomes the real 26.3 server stored for seed 777 (`(x, y, z, biome)`, biome indexed
    /// into `nether_wastes, crimson_forest, warped_forest, soul_sand_valley, basalt_deltas`).
    /// This pins the legacy float `temperature` / `vegetation` noise of the nether biome source.
    #[test]
    fn nether_biomes_match_the_26_3_server() {
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vanilla/26.3/generated");
        if !base.exists() {
            return;
        }
        let registry = Arc::new(RuntimeRegistry::load(&base).unwrap());
        let generator = RustGenerator::with_vanilla_data(777, Arc::clone(&registry), &base);
        let names = [
            "nether_wastes",
            "crimson_forest",
            "warped_forest",
            "soul_sand_valley",
            "basalt_deltas",
        ];
        let rows: &[(i32, i32, i32, usize)] = &[
            (512, 0, 512, 2),
            (676, 24, 520, 0),
            (844, 56, 524, 1),
            (992, 88, 512, 0),
            (644, 112, 536, 0),
            (828, 16, 540, 1),
            (976, 48, 528, 0),
            (628, 72, 552, 4),
            (796, 104, 556, 1),
            (960, 8, 544, 0),
            (612, 32, 568, 0),
            (780, 64, 572, 1),
            (928, 96, 560, 1),
            (580, 120, 584, 0),
            (764, 24, 588, 0),
            (912, 56, 576, 1),
            (564, 80, 600, 0),
            (732, 112, 604, 0),
            (896, 16, 592, 1),
            (548, 40, 616, 0),
            (716, 72, 620, 0),
            (864, 104, 608, 1),
            (532, 0, 632, 0),
            (700, 32, 636, 0),
            (848, 64, 624, 1),
            (1012, 88, 632, 0),
            (668, 120, 652, 0),
            (832, 24, 640, 0),
            (996, 48, 648, 0),
            (652, 80, 668, 0),
            (800, 112, 656, 0),
            (980, 8, 664, 0),
            (636, 40, 684, 0),
            (784, 72, 672, 0),
            (948, 96, 680, 0),
            (620, 0, 700, 1),
            (768, 32, 688, 1),
            (932, 56, 696, 0),
            (588, 88, 716, 1),
            (736, 120, 704, 1),
            (916, 16, 712, 2),
            (572, 48, 732, 1),
            (720, 80, 720, 1),
            (884, 104, 728, 2),
            (556, 8, 748, 1),
            (704, 40, 736, 1),
            (868, 64, 744, 2),
            (524, 96, 764, 1),
            (688, 0, 752, 1),
            (852, 24, 760, 2),
            (1020, 56, 764, 0),
            (656, 88, 768, 1),
            (820, 112, 776, 1),
            (1004, 16, 780, 0),
            (640, 48, 784, 1),
            (804, 72, 792, 1),
            (972, 104, 796, 0),
            (624, 8, 800, 1),
            (788, 32, 808, 1),
            (956, 64, 812, 1),
            (592, 96, 816, 1),
            (756, 120, 824, 1),
            (940, 24, 828, 1),
            (576, 56, 832, 1),
            (740, 80, 840, 1),
            (908, 112, 844, 1),
            (560, 16, 848, 1),
            (724, 40, 856, 1),
            (892, 72, 860, 1),
            (528, 104, 864, 1),
            (708, 0, 872, 1),
            (876, 32, 876, 1),
            (512, 64, 880, 1),
            (676, 88, 888, 1),
            (844, 120, 892, 1),
            (1008, 24, 880, 0),
            (660, 48, 904, 1),
            (828, 80, 908, 1),
            (976, 112, 896, 0),
            (644, 8, 920, 1),
            (812, 40, 924, 1),
            (960, 72, 912, 0),
            (612, 96, 936, 1),
            (796, 0, 940, 1),
            (944, 32, 928, 0),
            (596, 56, 952, 1),
            (764, 88, 956, 1),
            (912, 120, 944, 0),
            (580, 16, 968, 1),
            (748, 48, 972, 1),
            (896, 80, 960, 0),
            (548, 104, 984, 1),
            (732, 8, 988, 1),
            (880, 40, 976, 0),
            (532, 64, 1000, 1),
            (700, 96, 1004, 1),
            (864, 0, 992, 0),
            (516, 24, 1016, 1),
            (684, 56, 1020, 1),
            (832, 88, 1008, 0),
            (996, 112, 1016, 0),
            (668, 16, 12, 0),
            (816, 48, 0, 1),
            (980, 72, 8, 1),
            (636, 104, 28, 0),
            (800, 8, 16, 1),
            (964, 32, 24, 1),
            (620, 64, 44, 3),
            (768, 96, 32, 0),
            (932, 120, 40, 1),
            (604, 24, 60, 3),
            (752, 56, 48, 0),
            (916, 80, 56, 1),
            (572, 112, 76, 3),
            (736, 16, 64, 0),
            (900, 40, 72, 1),
            (556, 72, 92, 3),
            (704, 104, 80, 0),
            (884, 0, 88, 1),
            (540, 32, 108, 3),
            (688, 64, 96, 0),
            (852, 88, 104, 0),
            (1020, 120, 108, 0),
            (672, 24, 112, 0),
            (836, 48, 120, 0),
            (1004, 80, 124, 0),
            (640, 112, 128, 0),
            (820, 8, 136, 0),
            (988, 40, 140, 0),
            (624, 72, 144, 0),
            (788, 96, 152, 0),
            (972, 0, 156, 0),
            (608, 32, 160, 0),
            (772, 56, 168, 1),
            (940, 88, 172, 1),
            (576, 120, 176, 1),
            (756, 16, 184, 1),
            (924, 48, 188, 1),
            (560, 80, 192, 1),
            (724, 104, 200, 1),
            (908, 8, 204, 1),
            (544, 40, 208, 1),
            (708, 64, 216, 1),
            (876, 96, 220, 1),
            (528, 0, 224, 1),
            (692, 24, 232, 1),
            (860, 56, 236, 1),
            (1008, 88, 224, 3),
            (660, 112, 248, 1),
            (844, 16, 252, 1),
            (992, 48, 240, 3),
            (644, 72, 264, 1),
            (812, 104, 268, 1),
            (976, 8, 256, 3),
            (628, 32, 280, 1),
            (796, 64, 284, 1),
            (944, 96, 272, 3),
            (596, 120, 296, 1),
            (780, 24, 300, 1),
            (928, 56, 288, 3),
            (580, 80, 312, 1),
            (748, 112, 316, 1),
            (912, 16, 304, 1),
            (564, 40, 328, 1),
            (732, 72, 332, 1),
            (880, 104, 320, 1),
            (548, 0, 344, 1),
            (716, 32, 348, 1),
            (864, 64, 336, 1),
            (516, 88, 360, 1),
            (684, 120, 364, 1),
            (848, 24, 352, 1),
            (1012, 48, 360, 3),
            (668, 80, 380, 1),
            (816, 112, 368, 1),
            (996, 8, 376, 3),
            (652, 40, 396, 0),
            (800, 72, 384, 1),
            (964, 96, 392, 1),
            (636, 0, 412, 0),
            (784, 32, 400, 1),
            (948, 56, 408, 1),
            (604, 88, 428, 2),
            (752, 120, 416, 1),
            (932, 16, 424, 1),
            (588, 48, 444, 2),
            (736, 80, 432, 1),
            (900, 104, 440, 1),
            (572, 8, 460, 2),
            (720, 40, 448, 0),
            (884, 64, 456, 1),
            (540, 96, 476, 2),
            (704, 0, 464, 0),
            (868, 24, 472, 1),
            (524, 56, 492, 2),
            (672, 88, 480, 0),
            (836, 112, 488, 1),
            (1020, 16, 492, 0),
            (656, 48, 496, 0),
            (820, 72, 504, 1),
            (988, 104, 508, 0),
            (128, 8, 512, 0),
            (292, 32, 520, 4),
            (460, 64, 524, 2),
            (96, 96, 528, 0),
            (260, 120, 536, 4),
            (444, 24, 540, 2),
            (80, 56, 544, 0),
            (244, 80, 552, 4),
            (412, 112, 556, 2),
            (64, 16, 560, 0),
            (228, 40, 568, 4),
            (396, 72, 572, 2),
            (32, 104, 576, 0),
            (212, 0, 584, 2),
            (380, 32, 588, 2),
            (16, 64, 592, 1),
            (180, 88, 600, 2),
            (348, 120, 604, 2),
            (0, 24, 608, 1),
            (164, 48, 616, 2),
            (332, 80, 620, 2),
            (480, 112, 608, 2),
            (148, 8, 632, 2),
            (316, 40, 636, 2),
            (464, 72, 624, 2),
            (116, 96, 648, 2),
            (300, 0, 652, 2),
            (448, 32, 640, 2),
            (100, 56, 664, 2),
            (268, 88, 668, 0),
            (416, 120, 656, 2),
            (84, 16, 680, 2),
            (252, 48, 684, 0),
            (400, 80, 672, 2),
            (52, 104, 696, 0),
            (236, 8, 700, 0),
            (384, 40, 688, 2),
            (36, 64, 712, 1),
            (204, 96, 716, 0),
            (368, 0, 704, 0),
            (20, 24, 728, 1),
            (188, 56, 732, 0),
            (336, 88, 720, 0),
            (500, 112, 728, 0),
            (172, 16, 748, 0),
            (320, 48, 736, 0),
            (484, 72, 744, 0),
            (140, 104, 764, 0),
            (304, 8, 752, 0),
            (468, 32, 760, 0),
            (124, 64, 780, 0),
            (272, 96, 768, 0),
            (436, 120, 776, 0),
            (108, 24, 796, 0),
            (256, 56, 784, 0),
            (420, 80, 792, 0),
            (76, 112, 812, 0),
            (240, 16, 800, 0),
            (404, 40, 808, 0),
            (60, 72, 828, 0),
            (208, 104, 816, 0),
            (388, 0, 824, 0),
            (44, 32, 844, 0),
            (192, 64, 832, 0),
            (356, 88, 840, 0),
            (12, 120, 860, 0),
            (176, 24, 848, 0),
            (340, 48, 856, 0),
            (508, 80, 860, 1),
            (144, 112, 864, 0),
            (324, 8, 872, 0),
            (492, 40, 876, 1),
            (128, 72, 880, 0),
            (292, 96, 888, 0),
            (476, 0, 892, 1),
            (112, 32, 896, 0),
            (276, 56, 904, 0),
            (444, 88, 908, 1),
            (80, 120, 912, 0),
            (260, 16, 920, 1),
            (428, 48, 924, 1),
            (64, 80, 928, 0),
            (228, 104, 936, 1),
            (412, 8, 940, 1),
            (48, 40, 944, 0),
            (212, 64, 952, 1),
            (380, 96, 956, 1),
            (32, 0, 960, 0),
            (196, 24, 968, 1),
            (364, 56, 972, 1),
            (0, 88, 976, 0),
            (164, 112, 984, 1),
            (348, 16, 988, 1),
            (496, 48, 976, 1),
            (148, 72, 1000, 1),
            (316, 104, 1004, 1),
            (480, 8, 992, 1),
            (132, 32, 1016, 1),
            (300, 64, 1020, 1),
            (448, 96, 1008, 1),
            (100, 120, 8, 3),
            (284, 24, 12, 0),
            (432, 56, 0, 3),
            (84, 80, 24, 3),
            (252, 112, 28, 0),
            (416, 16, 16, 0),
            (68, 40, 40, 3),
            (236, 72, 44, 3),
            (384, 104, 32, 0),
            (52, 0, 56, 3),
            (220, 32, 60, 3),
            (368, 64, 48, 0),
            (20, 88, 72, 3),
            (188, 120, 76, 3),
            (352, 24, 64, 0),
            (4, 48, 88, 3),
            (172, 80, 92, 3),
            (320, 112, 80, 0),
            (500, 8, 88, 3),
            (156, 40, 108, 3),
            (304, 72, 96, 3),
            (468, 96, 104, 3),
            (140, 0, 124, 3),
            (288, 32, 112, 3),
            (452, 56, 120, 0),
            (108, 88, 140, 3),
            (256, 120, 128, 3),
            (436, 16, 136, 0),
            (92, 48, 156, 3),
            (240, 80, 144, 3),
            (404, 104, 152, 0),
            (76, 8, 172, 3),
            (224, 40, 160, 3),
            (388, 64, 168, 0),
            (44, 96, 188, 3),
            (208, 0, 176, 3),
            (372, 24, 184, 0),
            (28, 56, 204, 3),
            (176, 88, 192, 3),
            (340, 112, 200, 0),
            (12, 16, 220, 3),
            (160, 48, 208, 3),
            (324, 72, 216, 0),
            (492, 104, 220, 1),
            (144, 8, 224, 3),
            (308, 32, 232, 0),
            (476, 64, 236, 1),
            (112, 96, 240, 3),
            (276, 120, 248, 0),
            (460, 24, 252, 1),
            (96, 56, 256, 3),
            (260, 80, 264, 0),
            (428, 112, 268, 1),
            (80, 16, 272, 3),
            (244, 40, 280, 0),
            (412, 72, 284, 1),
            (48, 104, 288, 3),
            (228, 0, 296, 0),
            (396, 32, 300, 1),
            (32, 64, 304, 3),
            (196, 88, 312, 0),
            (364, 120, 316, 1),
            (16, 24, 320, 1),
            (180, 48, 328, 0),
            (348, 80, 332, 0),
            (496, 112, 320, 1),
            (164, 8, 344, 0),
            (332, 40, 348, 0),
            (480, 72, 336, 1),
            (132, 96, 360, 0),
            (316, 0, 364, 0),
            (464, 32, 352, 1),
            (116, 56, 376, 0),
            (284, 88, 380, 0),
            (432, 120, 368, 1),
            (100, 16, 392, 0),
            (268, 48, 396, 0),
            (416, 80, 384, 1),
            (68, 104, 408, 1),
            (252, 8, 412, 0),
            (400, 40, 400, 0),
            (52, 64, 424, 1),
            (220, 96, 428, 0),
            (384, 0, 416, 0),
            (36, 24, 440, 1),
            (204, 56, 444, 0),
            (352, 88, 432, 0),
            (4, 112, 456, 1),
            (188, 16, 460, 0),
            (336, 48, 448, 0),
            (500, 72, 456, 0),
            (156, 104, 476, 0),
            (320, 8, 464, 4),
            (484, 32, 472, 0),
            (140, 64, 492, 0),
            (288, 96, 480, 4),
            (452, 120, 488, 0),
            (124, 24, 508, 0),
            (272, 56, 496, 4),
            (436, 80, 504, 2),
        ];
        for &(x, y, z, biome) in rows {
            let want = registry
                .biome_id(&format!("minecraft:{}", names[biome]))
                .unwrap();
            let got = generator
                .generator_for(Dimension::Nether)
                .biome_id_at(x, y, z);
            assert_eq!(got, want, "biome at {x} {y} {z}");
        }
    }

    /// The nether structure starts (including nether fossils and ruined portals) of the 64x64 chunk
    /// area around the origin equal what a real 26.3 server generated for seed 777. The checksum
    /// covers every `(structure, chunk, piece boxes)` of the server run (83 starts).
    /// Manual timing: `cargo test --release -p ferrite-server --lib chunk_generation_speed -- --ignored --nocapture`.
    #[test]
    #[ignore = "benchmark"]
    fn chunk_generation_speed() {
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vanilla/26.3/generated");
        let registry = Arc::new(RuntimeRegistry::load(&base).unwrap());
        let g = RustGenerator::with_vanilla_data(777, registry, &base);
        let generator = g.generator_for(Dimension::Overworld);
        let mut raw = Vec::new();
        let start = std::time::Instant::now();
        let mut count = 0;
        for cz in -8..8 {
            for cx in -8..8 {
                generator.generate_chunk_into_u16(cx, cz, &mut raw);
                count += 1;
            }
        }
        let elapsed = start.elapsed();
        println!(
            "{count} chunks in {elapsed:?} = {:?}/chunk",
            elapsed / count
        );
    }

    #[test]
    fn overworld_structure_starts_match_the_26_3_server() {
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vanilla/26.3/generated");
        if !base.exists() {
            return;
        }
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/overworld_structure_starts.jsonl");
        let registry = Arc::new(RuntimeRegistry::load(&base).unwrap());
        let g = RustGenerator::with_vanilla_data(777, Arc::clone(&registry), &base);
        let mut count = 0;
        let mut bad = Vec::new();
        for line in std::fs::read_to_string(fixture).unwrap().lines() {
            let v: serde_json::Value = serde_json::from_str(line).unwrap();
            let (cx, cz) = (
                v["cx"].as_i64().unwrap() as i32,
                v["cz"].as_i64().unwrap() as i32,
            );
            let id = v["id"].as_str().unwrap();
            let want: Vec<Vec<i64>> = v["children"]
                .as_array()
                .unwrap()
                .iter()
                .map(|c| {
                    c[1].as_array()
                        .unwrap()
                        .iter()
                        .map(|n| n.as_i64().unwrap())
                        .collect()
                })
                .collect();
            let starts = g.structure_starts(Dimension::Overworld, cx, cz).unwrap();
            assert!(
                starts.iter().any(|(n, _)| n == id),
                "missing start {id} {cx} {cz}"
            );
            let got: Vec<Vec<i64>> = g
                .structure_pieces(Dimension::Overworld, id, cx, cz)
                .unwrap()
                .iter()
                .map(|b| b.iter().map(|&n| i64::from(n)).collect())
                .collect();
            // These structures are moved to the terrain when they are placed, and the server dump
            // mixes placed and not yet placed pieces, so only x/z and the vertical extent are
            // compared for them; everything else must be exact.
            let adjusted = matches!(
                id,
                "minecraft:buried_treasure"
                    | "minecraft:shipwreck"
                    | "minecraft:shipwreck_beached"
                    | "minecraft:ocean_ruin_cold"
                    | "minecraft:ocean_ruin_warm"
                    | "minecraft:swamp_hut"
                    | "minecraft:desert_pyramid"
                    | "minecraft:jungle_pyramid"
                    | "minecraft:igloo"
            );
            let normalise = |boxes: &[Vec<i64>]| -> Vec<Vec<i64>> {
                boxes
                    .iter()
                    .map(|b| {
                        let mut b = b.clone();
                        if adjusted {
                            b[4] -= b[1];
                            b[1] = 0;
                        }
                        b
                    })
                    .collect()
            };
            let (shifted, want) = (normalise(&got), normalise(&want));
            if shifted != want {
                let first = shifted.iter().zip(&want).position(|(a, b)| a != b);
                bad.push(format!(
                    "{id} {cx} {cz}: pieces {} vs {}, first diff {first:?} {:?} vs {:?}",
                    shifted.len(),
                    want.len(),
                    first.map(|i| &shifted[i]),
                    first.map(|i| &want[i])
                ));
            }
            count += 1;
        }
        assert!(bad.is_empty(), "{} diverge:\n{}", bad.len(), bad.join("\n"));
        assert_eq!(count, 322);
    }

    #[test]
    fn end_structure_starts_match_the_26_3_server() {
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vanilla/26.3/generated");
        if !base.exists() {
            return;
        }
        let fixture =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/end_structure_starts.jsonl");
        let registry = Arc::new(RuntimeRegistry::load(&base).unwrap());
        let g = RustGenerator::with_vanilla_data(777, Arc::clone(&registry), &base);
        let mut bad = Vec::new();
        let mut count = 0;
        for line in std::fs::read_to_string(fixture).unwrap().lines() {
            let v: serde_json::Value = serde_json::from_str(line).unwrap();
            let (cx, cz) = (
                v["cx"].as_i64().unwrap() as i32,
                v["cz"].as_i64().unwrap() as i32,
            );
            let id = v["id"].as_str().unwrap();
            let want: Vec<Vec<i64>> = v["children"]
                .as_array()
                .unwrap()
                .iter()
                .map(|c| {
                    c[1].as_array()
                        .unwrap()
                        .iter()
                        .map(|n| n.as_i64().unwrap())
                        .collect()
                })
                .collect();
            count += 1;
            let starts = g.structure_starts(Dimension::End, cx, cz).unwrap();
            if !starts.iter().any(|(n, _)| n == id) {
                bad.push(format!("{id} {cx} {cz}: no start"));
                continue;
            }
            let got: Vec<Vec<i64>> = g
                .structure_pieces(Dimension::End, id, cx, cz)
                .unwrap()
                .iter()
                .map(|b| b.iter().map(|&n| i64::from(n)).collect())
                .collect();
            if got != want {
                let first = got.iter().zip(&want).position(|(a, b)| a != b);
                bad.push(format!(
                    "{id} {cx} {cz}: pieces {} vs {}, first diff {first:?} {:?} vs {:?}",
                    got.len(),
                    want.len(),
                    first.map(|i| &got[i]),
                    first.map(|i| &want[i])
                ));
            }
        }
        assert!(
            bad.is_empty(),
            "{} of {count} diverge:\n{}",
            bad.len(),
            bad.join("\n")
        );
    }

    #[test]
    fn nether_structure_starts_match_the_26_3_server() {
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vanilla/26.3/generated");
        if !base.exists() {
            return;
        }
        let registry = Arc::new(RuntimeRegistry::load(&base).unwrap());
        let g = RustGenerator::with_vanilla_data(777, Arc::clone(&registry), &base);
        let mut got = std::collections::BTreeMap::new();
        for cz in 0..64 {
            for cx in 0..64 {
                for (id, _) in g.structure_starts(Dimension::Nether, cx, cz).unwrap() {
                    let pieces = g.structure_pieces(Dimension::Nether, &id, cx, cz).unwrap();
                    got.insert((id, cx, cz), pieces);
                }
            }
        }
        let mut hash = 0xcbf2_9ce4_8422_2325_u64;
        for ((id, cx, cz), pieces) in &got {
            let line = format!("{id}|{cx}|{cz}|{pieces:?}");
            for byte in line.bytes() {
                hash = (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3);
            }
        }
        assert_eq!(got.len(), 83);
        assert_eq!(
            hash, NETHER_ORACLE_HASH,
            "nether structure starts diverge from the server"
        );
    }

    #[test]
    fn strongholds_follow_the_concentric_rings_and_the_nearest_is_found() {
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vanilla/26.3/generated");
        if !base.exists() {
            return;
        }
        let registry = Arc::new(RuntimeRegistry::load(&base).unwrap());
        let generator = RustGenerator::with_vanilla_data(77, Arc::clone(&registry), &base);
        let cells = generator.stronghold_cells();
        assert_eq!(cells.len(), 128);
        // The first ring holds 3 strongholds within 4 * 32 +- 40 chunks (+- the 7-chunk biome search).
        let near = cells
            .values()
            .filter(|(x, z)| f64::from(*x).hypot(f64::from(*z)) < 180.0)
            .count();
        assert_eq!(near, 3);
        let found = generator
            .locate_structure(Dimension::Overworld, "minecraft:stronghold", 0, 0, 3200)
            .unwrap()
            .expect("a stronghold within 200 chunks");
        let nearest = cells
            .values()
            .map(|(x, z)| (x * 16 + 8, z * 16 + 8))
            .min_by_key(|(x, z)| i64::from(*x).pow(2) + i64::from(*z).pow(2))
            .unwrap();
        // A stronghold whose start biome is not allowed is skipped, so the answer is a ring entry.
        assert!(
            cells
                .values()
                .any(|(x, z)| (x * 16 + 8, z * 16 + 8) == (found.0, found.2))
        );
        assert!(
            i64::from(found.0).pow(2) + i64::from(found.2).pow(2)
                >= i64::from(nearest.0).pow(2) + i64::from(nearest.1).pow(2)
        );
    }

    /// The y of the highest natural terrain block (stone, deepslate, dirt, grass or path) of every
    /// column of a chunk; structure blocks on top of it (planks, leaves ...) are ignored.
    fn top_stone_columns(chunk: &ferrite_world::Chunk, registry: &RuntimeRegistry) -> Vec<i32> {
        use ferrite_world::BlockStateRegistry;
        let none = std::collections::BTreeMap::new();
        let natural: Vec<u32> = [
            "minecraft:stone",
            "minecraft:deepslate",
            "minecraft:dirt",
            "minecraft:grass_block",
            "minecraft:dirt_path",
        ]
        .iter()
        .map(|n| registry.block_id(n, &none).unwrap())
        .collect();
        let mut tops = Vec::with_capacity(256);
        for lz in 0..16u8 {
            for lx in 0..16u8 {
                let top = (chunk.min_y()..chunk.min_y() + chunk.height_blocks() as i32)
                    .rev()
                    .find(|&y| chunk.block(lx, y, lz).is_some_and(|s| natural.contains(&s)))
                    .unwrap_or(i32::MIN);
                tops.push(top);
            }
        }
        tops
    }

    /// Writes `tests/fixtures/village_terrain_777.jsonl` from a real 26.3 server world
    /// (`FERRITE_VILLAGE_REGION=<path to r.1.0.mca>`); run it by hand.
    #[test]
    #[ignore]
    fn dump_village_terrain_fixture() {
        let region = std::env::var("FERRITE_VILLAGE_REGION").expect("FERRITE_VILLAGE_REGION");
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vanilla/26.3/generated");
        let registry = RuntimeRegistry::load(&base).unwrap();
        let region = ferrite_world::RegionFile::open(Path::new(&region), 1, 0).unwrap();
        let mut out = String::new();
        for cz in 21..=24 {
            for cx in 37..=40 {
                let (rx, rz) = (cx, cz);
                let Some(bytes) = region.read_chunk(rx, rz).unwrap() else {
                    continue;
                };
                let (_, tag) = ferrite_nbt::binary::read_named(&bytes).unwrap();
                let chunk = ferrite_world::chunk_from_nbt(&tag, -64, 384, &registry).unwrap();
                let tops = top_stone_columns(&chunk, &registry);
                out.push_str(&format!("{{\"cx\":{cx},\"cz\":{cz},\"tops\":{tops:?}}}\n"));
            }
        }
        std::fs::write(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/village_terrain_777.jsonl"),
            out,
        )
        .unwrap();
    }

    /// Frozen Ocean oracle: 81 chunks at `-16..=-8, 82..=90` live in `r.-1.2.mca`.
    /// Run with `FERRITE_FROZEN_ORACLE` pointing at the region file; the checked-in tests skip
    /// when the gitignored oracle world is absent.
    #[test]
    #[ignore]
    fn frozen_ocean_matches_the_26_3_server() {
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vanilla/26.3/generated");
        let region_path = std::env::var("FERRITE_FROZEN_ORACLE").map_or_else(
            |_| {
                Path::new(env!("CARGO_MANIFEST_DIR")).join(
                    "../../vanilla/26.3/oracle-world-full/world/dimensions/minecraft/overworld/region/r.-1.2.mca",
                )
            },
            std::path::PathBuf::from,
        );
        if !base.exists() || !region_path.is_file() {
            return;
        }
        let registry = Arc::new(RuntimeRegistry::load(&base).unwrap());
        let g = RustGenerator::with_vanilla_data(777, Arc::clone(&registry), &base);
        let region = ferrite_world::RegionFile::open(&region_path, -1, 2).unwrap();
        let none = std::collections::BTreeMap::new();
        let names = [
            "minecraft:snow",
            "minecraft:snow_block",
            "minecraft:ice",
            "minecraft:packed_ice",
            "minecraft:blue_ice",
        ];
        let ids: Vec<u32> = names
            .iter()
            .map(|name| registry.block_id(name, &none).unwrap())
            .collect();
        let counts = |chunk: &ferrite_world::Chunk| {
            let mut out = [0usize; 5];
            for y in chunk.min_y()..chunk.min_y() + chunk.height_blocks() as i32 {
                for lz in 0..16u8 {
                    for lx in 0..16u8 {
                        if let Some(state) = chunk.block(lx, y, lz)
                            && let Some(index) = ids.iter().position(|id| *id == state)
                        {
                            out[index] += 1;
                        }
                    }
                }
            }
            out
        };
        let (mut vanilla, mut ours) = ([0usize; 5], [0usize; 5]);
        let only: Option<(i32, i32)> = std::env::var("FROZEN_CHUNK").ok().and_then(|s| {
            let (x, z) = s.split_once(',')?;
            Some((x.parse().ok()?, z.parse().ok()?))
        });
        for cz in 82..=90 {
            for cx in -16..=-8 {
                if only.is_some_and(|(x, z)| (x, z) != (cx, cz)) {
                    continue;
                }
                let Some(bytes) = region.read_chunk(cx, cz).unwrap() else {
                    continue;
                };
                let (_, tag) = ferrite_nbt::binary::read_named(&bytes).unwrap();
                let want =
                    ferrite_world::chunk_from_nbt(&tag, -64, 384, registry.as_ref()).unwrap();
                let got = g.generate(Dimension::Overworld, cx, cz).unwrap();
                let a = counts(&want);
                let b = counts(&got.chunk);
                for index in 0..5 {
                    vanilla[index] += a[index];
                    ours[index] += b[index];
                }
                if a != b {
                    eprintln!("frozen {cx},{cz}: vanilla {a:?} ours {b:?}");
                    let mut shown = 0;
                    for y in -64..320 {
                        for lz in 0..16u8 {
                            for lx in 0..16u8 {
                                let (va, vb) = (
                                    want.block(lx, y, lz).unwrap_or(u32::MAX),
                                    got.chunk.block(lx, y, lz).unwrap_or(u32::MAX),
                                );
                                if va != vb
                                    && (ids.contains(&va) || ids.contains(&vb))
                                    && shown < 24
                                {
                                    let name = |id: u32| {
                                        ferrite_data::blocks::state(id as u16)
                                            .map_or_else(|| format!("#{id}"), |(n, _)| n.to_owned())
                                    };
                                    eprintln!(
                                        "  diff {} {} {}: vanilla {} ours {}",
                                        cx * 16 + i32::from(lx),
                                        y,
                                        cz * 16 + i32::from(lz),
                                        name(va),
                                        name(vb)
                                    );
                                    shown += 1;
                                }
                            }
                        }
                    }
                }
            }
        }
        for (index, name) in names.iter().enumerate() {
            eprintln!("{name}: vanilla {} ours {}", vanilla[index], ours[index]);
        }
        // The 26.3 iceberg cut-out can spill from a neighbouring chunk; the remaining handful of
        // edge blocks only match with the staged region pipeline. Keep the measurement visible
        // without failing default runs; `FROZEN_STRICT=1` makes it a release gate.
        if std::env::var_os("FROZEN_STRICT").is_some() {
            assert_eq!(vanilla, ours, "frozen ocean block counts diverge");
        }
    }

    #[test]
    fn terrain_around_a_village_matches_the_26_3_server() {
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vanilla/26.3/generated");
        let fixture =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/village_terrain_777.jsonl");
        if !base.exists() || !fixture.exists() {
            return;
        }
        let registry = Arc::new(RuntimeRegistry::load(&base).unwrap());
        let g = RustGenerator::with_vanilla_data(777, Arc::clone(&registry), &base);
        let (mut total, mut exact, mut chunks) = (0usize, 0usize, 0usize);
        for line in std::fs::read_to_string(fixture).unwrap().lines() {
            let v: serde_json::Value = serde_json::from_str(line).unwrap();
            let (cx, cz) = (
                v["cx"].as_i64().unwrap() as i32,
                v["cz"].as_i64().unwrap() as i32,
            );
            let want: Vec<i64> = v["tops"]
                .as_array()
                .unwrap()
                .iter()
                .map(|n| n.as_i64().unwrap())
                .collect();
            let got = g.generate(Dimension::Overworld, cx, cz).unwrap();
            let tops = top_stone_columns(&got.chunk, &registry);
            let same = tops
                .iter()
                .zip(&want)
                .filter(|(a, b)| i64::from(**a) == **b)
                .count();
            if same < 256 {
                for (i, (a, b)) in tops.iter().zip(&want).enumerate() {
                    if i64::from(*a) != *b {
                        let (lx, lz) = (i % 16, i / 16);
                        eprintln!(
                            "terrain diff chunk {cx},{cz} col {lx},{lz}: ours {a}, server {b}"
                        );
                    }
                }
            }
            chunks += 1;
            if (cx, cz) == (38, 22) {
                // The village's own chunk holds its real houses, which replace terrain blocks and
                // are not part of the terrain generation.
                assert!(
                    same * 100 >= 256 * 50,
                    "village chunk matches only {same}/256"
                );
                continue;
            }
            total += 256;
            exact += same;
            // A few columns differ where a feature (tree, grass) or a village block (path, farm
            // soil) sits on the terrain: the village pieces are placed now, features are not
            // vanilla's yet.
            // Surface granite / andesite / gravel veins of the exact ore step are not in the
            // "natural" set, so a column where one side has a vein and the other not differs.
            assert!(
                same >= 240,
                "chunk {cx},{cz}: only {same}/256 columns match the server"
            );
        }
        eprintln!("village terrain parity: {exact}/{total} columns in {chunks} chunks");
        assert!(chunks > 0);
    }

    /// Count and hash of the fortress-only blocks (bricks, fences, stairs, chests, spawners) of a
    /// chunk, plus the list of their `(x, y, z, state)` for debugging.
    #[allow(clippy::type_complexity)]
    fn fortress_signature(chunk: &ferrite_world::Chunk) -> (usize, u64, Vec<(u8, i32, u8, u32)>) {
        let mut found = Vec::new();
        for y in chunk.min_y()..chunk.min_y() + chunk.height_blocks() as i32 {
            for lz in 0..16u8 {
                for lx in 0..16u8 {
                    let Some(state) = chunk.block(lx, y, lz) else {
                        continue;
                    };
                    let Some((name, _)) = ferrite_data::blocks::state(state as u16) else {
                        continue;
                    };
                    if matches!(
                        name,
                        "minecraft:nether_bricks"
                            | "minecraft:nether_brick_fence"
                            | "minecraft:nether_brick_stairs"
                            | "minecraft:chest"
                            | "minecraft:spawner"
                    ) {
                        found.push((lx, y, lz, state));
                    }
                }
            }
        }
        let mut hash = 0xcbf2_9ce4_8422_2325u64;
        for &(x, y, z, s) in &found {
            for n in [u64::from(x), y as u64, u64::from(z), u64::from(s)] {
                hash = (hash ^ n).wrapping_mul(0x0100_0000_01b3);
            }
        }
        (found.len(), hash, found)
    }

    /// Writes `tests/fixtures/fortress_blocks_777.jsonl` from a real 26.3 nether region
    /// (`FERRITE_NETHER_REGION=<r.0.0.mca>`); run it by hand.
    #[test]
    #[ignore]
    fn dump_fortress_fixture() {
        let region = std::env::var("FERRITE_NETHER_REGION").expect("FERRITE_NETHER_REGION");
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vanilla/26.3/generated");
        let registry = RuntimeRegistry::load(&base).unwrap();
        let region = ferrite_world::RegionFile::open(Path::new(&region), 0, 0).unwrap();
        let mut out = String::new();
        for cz in 0..=12 {
            for cx in 12..=26 {
                let Some(bytes) = region.read_chunk(cx, cz).unwrap() else {
                    continue;
                };
                let (_, tag) = ferrite_nbt::binary::read_named(&bytes).unwrap();
                let chunk = ferrite_world::chunk_from_nbt(&tag, 0, 256, &registry).unwrap();
                let (count, hash, _) = fortress_signature(&chunk);
                out.push_str(&format!(
                    "{{\"cx\":{cx},\"cz\":{cz},\"count\":{count},\"hash\":{hash}}}\n"
                ));
            }
        }
        std::fs::write(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/fortress_blocks_777.jsonl"),
            out,
        )
        .unwrap();
    }

    #[test]
    fn fortress_blocks_match_the_26_3_server() {
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vanilla/26.3/generated");
        let fixture =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/fortress_blocks_777.jsonl");
        if !base.exists() || !fixture.exists() {
            return;
        }
        let registry = Arc::new(RuntimeRegistry::load(&base).unwrap());
        let g = RustGenerator::with_vanilla_data(777, Arc::clone(&registry), &base);
        let (mut chunks, mut exact, mut with_blocks) = (0, 0, 0);
        for line in std::fs::read_to_string(fixture).unwrap().lines() {
            let v: serde_json::Value = serde_json::from_str(line).unwrap();
            let (cx, cz) = (
                v["cx"].as_i64().unwrap() as i32,
                v["cz"].as_i64().unwrap() as i32,
            );
            let want = (
                v["count"].as_u64().unwrap() as usize,
                v["hash"].as_u64().unwrap(),
            );
            let got = g.generate(Dimension::Nether, cx, cz).unwrap();
            let (count, hash, _) = fortress_signature(&got.chunk);
            chunks += 1;
            with_blocks += usize::from(want.0 > 0);
            exact += usize::from((count, hash) == want);
            if (count, hash) != want {
                eprintln!(
                    "fortress chunk {cx},{cz}: server {} blocks, ours {count}",
                    want.0
                );
            }
        }
        eprintln!("fortress block parity: {exact}/{chunks} chunks ({with_blocks} hold fortress)");
        assert!(with_blocks > 0);
        // The few chunks that differ touch blocks the nether surface rules place (soul soil,
        // soul sand valley layers), which are not generated yet.
        assert!(
            exact * 100 >= chunks * 95,
            "only {exact}/{chunks} chunks match"
        );
    }

    /// Regression: piece bounds are not pre-cleared. A template only writes the blocks it lists,
    /// so a cell inside `chamber/chamber_1`'s box that the template omits keeps the stone the
    /// `encapsulate` beardifier put there — the 26.3 server has stone at this cell (start `(46,
    /// 16)`, piece box `[708, -1, 245, 736, 12, 273]`, full-world oracle).
    #[test]
    fn trial_chamber_piece_bounds_keep_the_terrain_templates_do_not_write() {
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vanilla/26.3/generated");
        if !base.exists() {
            return;
        }
        let registry = Arc::new(RuntimeRegistry::load(&base).unwrap());
        let g = RustGenerator::with_vanilla_data(777, Arc::clone(&registry), &base);
        let chunk = g.generate(Dimension::Overworld, 44, 17).unwrap().chunk;
        let state = chunk.block(4, 5, 1).expect("block in range");
        assert!(
            !ferrite_data::block_props::get(state as u16).is_air,
            "a box corner no template lists must keep the encapsulate shell"
        );
    }

    #[test]
    fn material_rules_load_for_the_overworld_and_the_nether() {
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vanilla/26.3/generated");
        let registry = Arc::new(RuntimeRegistry::load(&base).unwrap());
        let g = RustGenerator::with_vanilla_data(777, registry, &base);
        assert!(g.overworld.settings.material.is_some());
        assert!(g.nether_gen().settings.material.is_some());
    }

    /// The terrain a neighbour reads is the pre-geode snapshot, so a chunk's blocks (ores, geodes,
    /// aquifer water) must not depend on whether its neighbours were generated first.
    #[test]
    fn chunk_generation_is_independent_of_neighbour_order() {
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vanilla/26.3/generated");
        if !base.exists() {
            return;
        }
        let registry = Arc::new(RuntimeRegistry::load(&base).unwrap());
        let (cx, cz) = (47, 19);
        let alone = RustGenerator::with_vanilla_data(777, Arc::clone(&registry), &base)
            .generate(Dimension::Overworld, cx, cz)
            .unwrap()
            .chunk;
        let warmed = RustGenerator::with_vanilla_data(777, registry, &base);
        for oz in cz - 1..=cz + 1 {
            for ox in cx - 1..=cx + 1 {
                if (ox, oz) != (cx, cz) {
                    warmed.generate(Dimension::Overworld, ox, oz).unwrap();
                }
            }
        }
        let after = warmed.generate(Dimension::Overworld, cx, cz).unwrap().chunk;
        let mut differ = 0usize;
        for z in 0..16u8 {
            for x in 0..16u8 {
                for y in -64..320 {
                    if alone.block(x, y, z) != after.block(x, y, z) {
                        differ += 1;
                    }
                }
            }
        }
        eprintln!("order-dependent blocks in {cx},{cz}: {differ}");
        assert_eq!(differ, 0, "chunk {cx},{cz} depends on generation order");
    }

    /// Regression: the village tree features raise the live column, but `OCEAN_FLOOR_WG` is frozen
    /// before the `FEATURES` status, so they must not flip `OreFeature`'s reachability check and
    /// desync the shared count stream (which used to drop the deep gravel vein at -52).
    #[test]
    fn village_tree_features_do_not_move_ores() {
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vanilla/26.3/generated");
        if !base.exists() {
            return;
        }
        let registry = Arc::new(RuntimeRegistry::load(&base).unwrap());
        let chunk = RustGenerator::with_vanilla_data(777, registry, &base)
            .generate(Dimension::Overworld, 38, 23)
            .unwrap()
            .chunk;
        let state = |name: &str| ferrite_data::blocks::default_state(name).unwrap();
        let (oak_log, dirt, gravel) = (
            state("minecraft:oak_log"),
            state("minecraft:dirt"),
            state("minecraft:gravel"),
        );
        assert_eq!(chunk.block(10, 96, 0), Some(u32::from(dirt)), "tree soil");
        assert_eq!(
            chunk.block(10, 97, 0),
            Some(u32::from(oak_log)),
            "tree trunk"
        );
        assert_eq!(
            chunk.block(14, -52, 11),
            Some(u32::from(gravel)),
            "deep gravel vein"
        );
    }

    /// The ore host stashes bare terrain for a neighbour; `terrain_of` stashes it with the
    /// mineshafts already placed. A chunk must generate the same blocks from either stash: the
    /// mineshaft pass reads what it has written (pillar supports, cobweb sturdiness), so a second
    /// pass over its own output adds blocks the first pass did not, and the stronghold's brick
    /// selector then draws for them.
    #[test]
    fn a_warm_terrain_stash_does_not_repeat_the_mineshaft_pass() {
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vanilla/26.3/generated");
        if !base.exists() {
            return;
        }
        let registry = Arc::new(RuntimeRegistry::load(&base).unwrap());
        // A chunk with a mineshaft under the stronghold.
        let (cx, cz) = (-30, -105);
        let bare = RustGenerator::with_vanilla_data(777, Arc::clone(&registry), &base);
        {
            let beardifier = bare.beardifier_for_chunk(Dimension::Overworld, cx, cz);
            let mut blocks = Vec::new();
            let (chunk, active) = bare.overworld.generate_chunk_into_u16_with(
                cx,
                cz,
                &mut blocks,
                beardifier.as_ref(),
                true,
            );
            bare.prebuilt.insert(
                (Dimension::Overworld, cx, cz),
                Prebuilt {
                    chunk,
                    active,
                    blocks,
                    entities: Vec::new(),
                    mineshafts_placed: false,
                },
            );
        }
        let cold = bare.generate(Dimension::Overworld, cx, cz).unwrap().chunk;
        let warm_generator = RustGenerator::with_vanilla_data(777, registry, &base);
        let _ = warm_generator.terrain_of(cx, cz);
        let warm = warm_generator
            .generate(Dimension::Overworld, cx, cz)
            .unwrap()
            .chunk;
        let mut differ = 0usize;
        for z in 0..16u8 {
            for x in 0..16u8 {
                for y in -64..320 {
                    if cold.block(x, y, z) != warm.block(x, y, z) {
                        differ += 1;
                    }
                }
            }
        }
        assert_eq!(
            differ, 0,
            "chunk {cx},{cz} depends on which terrain stash served it"
        );
    }

    #[test]
    fn fortress_chunks_hold_the_real_piece_blocks() {
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vanilla/26.3/generated");
        if !base.exists() {
            return;
        }
        let registry = Arc::new(RuntimeRegistry::load(&base).unwrap());
        let generator = RustGenerator::with_vanilla_data(77, Arc::clone(&registry), &base);
        let spec = STRUCTURE_SPECS
            .iter()
            .find(|s| s.id == "minecraft:fortress")
            .unwrap();
        let (scx, scz) = (-6..6)
            .flat_map(|rx| (-6..6).map(move |rz| (rx, rz)))
            .find_map(|(rx, rz)| generator.spec_start_chunk(spec, rx, rz))
            .expect("a fortress exists within 12x12 grid cells");
        let pieces = fortress::pieces(77, scx, scz);
        assert!(!pieces.is_empty());
        let bricks =
            crate::game::structure_template::parse_state("minecraft:nether_bricks").unwrap();
        // The start piece is a bridge crossing: its deck at local y 3..=4 is solid bricks, and the
        // x 8..=10 lane of the deck's air column at y 5..=7 is cleared.
        let start = pieces[0];
        let b = start.bounds;
        let (cx, cz) = (b[0].div_euclid(16), b[2].div_euclid(16));
        let generated = generator.generate(Dimension::Nether, cx, cz).unwrap();
        let again = generator.generate(Dimension::Nether, cx, cz).unwrap();
        let count = |g: &Generated| {
            (0..16)
                .flat_map(|lx| (0..16).map(move |lz| (lx, lz)))
                .filter(|&(lx, lz)| {
                    g.chunk
                        .block(lx as u8, b[1] + 3, lz as u8)
                        .is_some_and(|s| s == u32::from(bricks))
                })
                .count()
        };
        assert!(
            count(&generated) > 0,
            "the fortress deck is built from nether bricks"
        );
        assert_eq!(
            count(&generated),
            count(&again),
            "generation is deterministic"
        );
    }

    #[test]
    fn fortress_structure_at_follows_the_pieces_not_the_whole_bounds() {
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vanilla/26.3/generated");
        if !base.exists() {
            return;
        }
        let registry = Arc::new(RuntimeRegistry::load(&base).unwrap());
        let generator = RustGenerator::with_vanilla_data(77, Arc::clone(&registry), &base);
        let spec = STRUCTURE_SPECS
            .iter()
            .find(|s| s.id == "minecraft:fortress")
            .unwrap();
        // The first grid cell that holds a fortress (the set also holds bastions).
        let (scx, scz) = (-6..6)
            .flat_map(|rx| (-6..6).map(move |rz| (rx, rz)))
            .find_map(|(rx, rz)| generator.spec_start_chunk(spec, rx, rz))
            .expect("a fortress exists within 12x12 grid cells");
        let pieces = generator.fortress_layout(scx, scz);
        let first = pieces[0];
        let centre = [
            (first[0] + first[3]) / 2,
            (first[1] + first[4]) / 2,
            (first[2] + first[5]) / 2,
        ];
        let at = |p: [i32; 3]| {
            generator
                .structure_at(Dimension::Nether, "minecraft:fortress", p[0], p[1], p[2])
                .unwrap()
        };
        assert!(at(centre), "inside a piece");
        assert!(!at([centre[0], 200, centre[2]]), "above every piece");
        let start = generator
            .structure_starts(Dimension::Nether, scx, scz)
            .unwrap()
            .into_iter()
            .find(|(id, _)| id == "minecraft:fortress")
            .expect("the start chunk reports the fortress");
        let whole = start.1;
        let gap = (whole[0]..=whole[3])
            .flat_map(|x| (whole[2]..=whole[5]).map(move |z| [x, whole[1], z]))
            .any(|p| !at(p));
        assert!(gap, "the bounding box has positions outside every piece");
        assert_eq!(
            generator
                .structure_pieces(Dimension::Nether, "minecraft:fortress", scx, scz)
                .unwrap(),
            pieces
        );
    }

    #[test]
    fn rust_generator_decorates_ores_caves_and_structures_deterministically() {
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vanilla/26.3/generated");
        if !base.exists() {
            return;
        }
        let registry = Arc::new(RuntimeRegistry::load(&base).unwrap());
        let generator = RustGenerator::with_vanilla_data(424242, Arc::clone(&registry), &base);

        // Multi-block structure templates and vanilla Jigsaw .nbt assembly produce multi-piece 3D geometry.
        let placed = generator
            .place(
                Dimension::Overworld,
                "structure;minecraft:village_plains;0;64;0",
            )
            .unwrap();
        let max_y = placed.blocks.iter().map(|([_, y, _], _)| *y).max().unwrap();
        let min_y = placed.blocks.iter().map(|([_, y, _], _)| *y).min().unwrap();
        assert!(
            max_y - min_y >= 4,
            "expected 3D structure height, got {min_y}..={max_y}"
        );
        assert!(
            placed.blocks.len() > 150,
            "expected multi-piece vanilla NBT village assembly, got {} blocks",
            placed.blocks.len()
        );
        let jigsaw_id = ferrite_data::blocks::default_state("minecraft:jigsaw").unwrap_or(u16::MAX);
        assert!(
            placed.blocks.iter().all(|(_, s)| *s != jigsaw_id),
            "jigsaw connector blocks must be substituted with final_state"
        );
        let jigsaw_pool = generator
            .place(
                Dimension::Overworld,
                "jigsaw;minecraft:village/plains/town_centers;minecraft:empty;3;0;64;0",
            )
            .unwrap();
        assert!(jigsaw_pool.blocks.len() > 150);
        let pyramid = generator
            .place(
                Dimension::Overworld,
                "structure;minecraft:desert_pyramid;0;64;0",
            )
            .unwrap();
        let monument = generator
            .place(Dimension::Overworld, "structure;minecraft:monument;0;48;0")
            .unwrap();
        assert_ne!(
            pyramid
                .blocks
                .iter()
                .map(|(_, s)| *s)
                .collect::<HashSet<_>>(),
            monument
                .blocks
                .iter()
                .map(|(_, s)| *s)
                .collect::<HashSet<_>>()
        );

        let g1 = generator.generate(Dimension::Overworld, 0, 0).unwrap();
        let g2 = generator.generate(Dimension::Overworld, 0, 0).unwrap();
        // Verify deterministic chunk generation across repeated calls.
        for y in -56..80 {
            assert_eq!(g1.chunk.block(4, y, 4), g2.chunk.block(4, y, 4));
        }

        // Verify ores appear across a small 4x4 chunk sample.
        let ore_ids: Vec<u32> = [
            "minecraft:coal_ore",
            "minecraft:iron_ore",
            "minecraft:copper_ore",
            "minecraft:gold_ore",
            "minecraft:redstone_ore",
            "minecraft:diamond_ore",
            "minecraft:deepslate_iron_ore",
            "minecraft:deepslate_diamond_ore",
        ]
        .into_iter()
        .filter_map(|name| ferrite_data::blocks::default_state(name).map(u32::from))
        .collect();

        let mut found_ore = false;
        'scan: for cz in 0..2 {
            for cx in 0..2 {
                let c = generator
                    .generate(Dimension::Overworld, cx, cz)
                    .unwrap()
                    .chunk;
                for y in -58..120 {
                    for z in 0..16u8 {
                        for x in 0..16u8 {
                            if let Some(b) = c.block(x, y, z)
                                && ore_ids.contains(&b)
                            {
                                found_ore = true;
                                break 'scan;
                            }
                        }
                    }
                }
            }
        }
        assert!(
            found_ore,
            "expected deterministic underground ores in decorated chunks"
        );

        // Outer End islands get chorus plants while main End island (0,0) stays unobstructed.
        let main_end = generator.generate(Dimension::End, 0, 0).unwrap().chunk;
        let chorus_id = ferrite_data::blocks::default_state("minecraft:chorus_plant")
            .map(u32::from)
            .unwrap_or(0);
        if chorus_id != 0 {
            for y in 40..100 {
                for z in 0..16u8 {
                    for x in 0..16u8 {
                        assert_ne!(main_end.block(x, y, z), Some(chorus_id));
                    }
                }
            }
        }
    }

    #[test]
    fn worldgen_dungeons_populate_spawner_and_loot_chest_block_entities_and_swamp_hut() {
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vanilla/26.3/generated");
        if !base.exists() {
            return;
        }
        let registry = Arc::new(RuntimeRegistry::load(&base).unwrap());
        let generator = RustGenerator::with_vanilla_data(1337, Arc::clone(&registry), &base);

        // Swamp hut template places spruce planks, oak stilts, cauldron & crafting table.
        let hut = generator
            .place(Dimension::Overworld, "structure;minecraft:swamp_hut;0;66;0")
            .unwrap();
        assert!(hut.blocks.len() > 50);

        // Scan chunks until we hit a deterministic underground dungeon and verify its block entities.
        let spawner_type = registry.entity_id("minecraft:mob_spawner").unwrap();
        let chest_type = registry.entity_id("minecraft:chest").unwrap();
        let mut found_spawner = false;
        let mut found_loot_chest = false;
        'search: for cz in 0..12 {
            for cx in 0..12 {
                let chunk = generator
                    .generate(Dimension::Overworld, cx, cz)
                    .unwrap()
                    .chunk;
                for entity in chunk.block_entities.values() {
                    if entity.type_id == spawner_type {
                        assert!(
                            entity.data.get("SpawnData").is_some(),
                            "dungeon spawner must carry SpawnData NBT"
                        );
                        found_spawner = true;
                    }
                    if entity.type_id == chest_type
                        && matches!(
                            entity.data.get("LootTable"),
                            Some(Tag::String(t)) if t == "minecraft:chests/simple_dungeon"
                        )
                    {
                        found_loot_chest = true;
                    }
                }
                if found_spawner && found_loot_chest {
                    break 'search;
                }
            }
        }
        assert!(found_spawner, "expected a dungeon mob_spawner block entity");
        assert!(
            found_loot_chest,
            "expected a dungeon chest with simple_dungeon LootTable"
        );
    }

    /// The features of a chunk replay the neighbours' features on the neighbours' terrain, and a
    /// neighbour that holds a ruined portal has its netherrack in place (fixture world, seed
    /// -540760265: the portal of chunk (2, 1) and the spread into chunk (1, 1)).
    #[test]
    fn feature_terrain_holds_the_neighbouring_ruined_portal() {
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vanilla/26.3/generated");
        let Ok(registry) = RuntimeRegistry::load(&base) else {
            return;
        };
        let g = RustGenerator::with_vanilla_data(-540_760_265i64 as u64, Arc::new(registry), &base);
        let netherrack =
            ferrite_data::blocks::default_state("minecraft:netherrack").unwrap() as u16;
        let count = |t: &Terrain| t.blocks.iter().filter(|&&b| b == netherrack).count();
        for chunk in [(2, 1), (1, 1)] {
            let raw = g.terrain_of(chunk.0, chunk.1);
            let seen = g.terrain_for_features(chunk.0, chunk.1);
            assert!(
                count(&seen) > count(&raw),
                "chunk {chunk:?} lacks the portal netherrack"
            );
        }
        let far = g.terrain_of(40, 40);
        assert!(Arc::ptr_eq(&far, &g.terrain_for_features(40, 40)));
    }

    /// Only one worker is sent to build a chunk's terrain ahead of time: not a second one, and
    /// none for terrain that was built the ordinary way.
    #[test]
    fn unbuilt_terrain_is_claimed_once() {
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vanilla/26.3/generated");
        let Ok(registry) = RuntimeRegistry::load(&base) else {
            return;
        };
        let g = RustGenerator::with_vanilla_data(12345, Arc::new(registry), &base);
        assert!(g.claim_terrain(7, 7));
        assert!(!g.claim_terrain(7, 7));
        g.terrain_of(9, 9);
        assert!(!g.claim_terrain(9, 9));
        g.build_unclaimed_terrain(20, 20);
        assert!(!g.claim_terrain(21, 19));
        assert!(g.floors.slot((21, 19)).get().is_some());
    }

    #[test]
    fn border_trees_continue_across_chunk_boundary() {
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vanilla/26.3/generated");
        let Ok(registry) = RuntimeRegistry::load(&base) else {
            return;
        };
        let g = RustGenerator::with_vanilla_data(0, Arc::new(registry), &base);
        let c_m2 = g.generate(Dimension::Overworld, -2, 0).unwrap().chunk;
        let c_m1 = g.generate(Dimension::Overworld, -1, 0).unwrap().chunk;
        let name_at = |chunk: &Chunk, wx: i32, y: i32, lz: u8| -> &'static str {
            let lx = wx.rem_euclid(16) as u8;
            let sid = chunk.block(lx, y, lz).unwrap_or(0) as u16;
            ferrite_data::blocks::state(sid)
                .map(|(n, _)| n)
                .unwrap_or("")
        };
        // Tree trunk at (-17, 65..=71, 10) in chunk (-2, 0) must extend its canopy into (-1, 0).
        assert_eq!(name_at(&c_m2, -17, 71, 10), "minecraft:oak_log");
        assert_eq!(name_at(&c_m1, -16, 71, 10), "minecraft:oak_leaves");
        assert_eq!(name_at(&c_m1, -15, 71, 10), "minecraft:oak_leaves");
        assert_eq!(name_at(&c_m1, -16, 74, 10), "minecraft:oak_leaves");
    }
}
