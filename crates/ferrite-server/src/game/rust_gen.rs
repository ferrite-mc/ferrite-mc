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
use ferrite_worldgen::vanilla_loader::{
    load_end_generator, load_multi_noise_biomes, load_nether_generator, load_overworld_generator,
};

use std::hash::{Hash, Hasher};

use parking_lot::RwLock;

use super::Dimension;
use super::fx::{FxHasher, FxMap};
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
    blocks: Vec<u16>,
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

/// The chunk of the last terrain lookup of an [`OreHost`] and its terrain.
type LastTerrain = ((i32, i32), Arc<Terrain>);

/// The world around an overworld chunk as the ore features see it.
struct OreHost<'a> {
    generator: &'a RustGenerator,
    seen: std::cell::RefCell<HashMap<(i32, i32), Arc<Terrain>>>,
    /// The chunk the last lookup hit: the features read many neighbouring blocks in a row.
    last: std::cell::RefCell<Option<LastTerrain>>,
}

impl OreHost<'_> {
    fn terrain(&self, chunk: (i32, i32)) -> Arc<Terrain> {
        if let Some((at, terrain)) = &*self.last.borrow()
            && *at == chunk
        {
            return terrain.clone();
        }
        let terrain = self
            .seen
            .borrow_mut()
            .entry(chunk)
            .or_insert_with(|| self.generator.terrain_for_features(chunk.0, chunk.1))
            .clone();
        *self.last.borrow_mut() = Some((chunk, terrain.clone()));
        terrain
    }
}

impl ore_features::Host for OreHost<'_> {
    fn ocean_floor(&self, origin: (i32, i32), x: i32, z: i32) -> i32 {
        let chunk = (x.div_euclid(16), z.div_euclid(16));
        let column = (z.rem_euclid(16) * 16 + x.rem_euclid(16)) as usize;
        let terrain = self.terrain(chunk);
        // The origin chunk's structures are placed before its ores; a neighbour's only if it was
        // decorated first, which is taken as not.
        if chunk == origin {
            terrain.built_floors[column]
        } else {
            terrain.floors[column]
        }
    }

    fn block(&self, x: i32, y: i32, z: i32) -> Option<u16> {
        let chunk = (x.div_euclid(16), z.div_euclid(16));
        let terrain = self.terrain(chunk);
        let layer = usize::try_from(y - terrain.min_y).ok()?;
        let column = (z.rem_euclid(16) * 16 + x.rem_euclid(16)) as usize;
        // Above the generated sections the terrain is air.
        Some(
            terrain
                .blocks
                .get(layer * 256 + column)
                .copied()
                .unwrap_or(self.generator.deco.air as u16),
        )
    }

    fn biome(&self, x: i32, y: i32, z: i32) -> String {
        let quart = zoomed_quart(self.generator.zoom_seed, x, y, z);
        let chunk = (quart.0.div_euclid(4), quart.2.div_euclid(4));
        let terrain = self.terrain(chunk);
        let block_y = quart.1 * 4 - terrain.min_y;
        if block_y >= 0 {
            let section = (block_y >> 4) as usize;
            let index = section * 64
                + (((block_y >> 2) & 3) * 4 + quart.2.rem_euclid(4)) as usize * 4
                + quart.0.rem_euclid(4) as usize;
            if let Some(&id) = terrain.biomes.get(index) {
                return self.generator.biome_name_of(id);
            }
        }
        self.generator
            .biome_at(Dimension::Overworld, quart.0 * 4, quart.1 * 4, quart.2 * 4)
            .unwrap_or_default()
    }

    fn chunk_biomes(&self, cx: i32, cz: i32) -> Option<std::collections::HashSet<String>> {
        let terrain = self.terrain((cx, cz));
        let mut seen_ids = std::collections::HashSet::new();
        let mut names = std::collections::HashSet::new();
        for &id in &terrain.biomes {
            if seen_ids.insert(id) {
                names.insert(self.generator.biome_name_of(id));
            }
        }
        Some(names)
    }

    fn block_top_y(&self, x: i32, z: i32) -> Option<i32> {
        let chunk = (x.div_euclid(16), z.div_euclid(16));
        let terrain = self.terrain(chunk);
        let layers = (terrain.blocks.len() / 256) as i32;
        Some(terrain.min_y + layers - 1)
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
            && let Some(shared) = self.generator.nether_terrain.lock().unwrap().get(&chunk)
        {
            let arc = shared.clone();
            self.seen.borrow_mut().insert(chunk, arc.clone());
            return arc;
        }
        let beardifier = self
            .generator
            .beardifier_for_chunk(self.dimension, chunk.0, chunk.1);
        let mut buf = Vec::new();
        let (c, active) = self
            .generator
            .generator_for(self.dimension)
            .generate_chunk_into_u16_with(chunk.0, chunk.1, &mut buf, beardifier.as_ref(), true);
        {
            let mut stash = self.generator.prebuilt.lock().unwrap();
            if stash.len() >= 256 {
                stash.clear();
            }
            stash.insert(
                (self.dimension, chunk.0, chunk.1),
                Prebuilt {
                    chunk: c,
                    active,
                    blocks: buf.clone(),
                    entities: Vec::new(),
                    mineshafts_placed: false,
                },
            );
        }
        let arc = Arc::new(buf);
        if self.dimension == Dimension::Nether {
            let mut guard = self.generator.nether_terrain.lock().unwrap();
            if guard.len() > 2048 {
                guard.clear();
            }
            guard.insert(chunk, arc.clone());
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

type TerrainSlot = Arc<std::sync::OnceLock<Arc<Terrain>>>;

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
    pending_entities: std::sync::Mutex<HashMap<(u8, i32, i32), Vec<Compound>>>,
    /// Lazily loaded (parallel via std::thread::scope) Overworld feature tables.
    overworld_features: std::sync::OnceLock<OverworldFeatures>,
    /// Lazily loaded Nether decoration steps (only initialized when a Nether chunk is generated).
    nether_features: std::sync::OnceLock<Vec<ore_features::Features>>,
    /// Lazily loaded End decoration steps (only initialized when an End chunk is generated).
    end_features: std::sync::OnceLock<Vec<ore_features::Features>>,
    /// `BiomeManager.obfuscateSeed` of the world seed, for the fiddled biome lookups of features.
    zoom_seed: i64,
    /// `OCEAN_FLOOR_WG` heights (first free y) of overworld chunks, for the ore probes.
    /// Each entry is wrapped in `OnceLock` so concurrent chunk workers share a single
    /// terrain computation per `(x, z)` instead of duplicating 3×3 neighbour terrain work.
    floors: std::sync::Mutex<HashMap<(i32, i32), TerrainSlot>>,
    /// The netherrack/magma a ruined portal's spread wrote beyond its own chunk, by the chunk that
    /// placed the portal (vanilla's `WorldGenRegion` writes them into the neighbour).
    portal_spills: std::sync::Mutex<HashMap<(i32, i32), Arc<PortalSpill>>>,
    /// The overworld terrain with the ruined portals around it standing (see `terrain_for_features`).
    portal_terrain: std::sync::Mutex<HashMap<(i32, i32), Arc<Terrain>>>,
    /// Terrain built for a neighbour's ore step, kept for the chunk's own `generate`.
    prebuilt: std::sync::Mutex<HashMap<(Dimension, i32, i32), Prebuilt>>,
    /// Raw Nether terrain cache for 3×3 neighbour feature lookups (bounded to 2048 chunks).
    nether_terrain: std::sync::Mutex<ChunkBlocksCache>,
}

/// The blocks a ruined portal's spread wrote beyond its own chunk.
type PortalSpill = Vec<([i32; 3], u16)>;

/// What a jigsaw structure's feature pieces run on: the decoration engine, the host it reads the
/// neighbouring terrain from, and the overlay for writes beyond the chunk.
struct StructureFeatures<'a> {
    features: &'a ore_features::Features,
    host: &'a dyn ore_features::Host,
    /// The chunk's `_WG` heightmaps, frozen before the `FEATURES` status.
    frozen: Option<&'a ore_features::WorldgenHeights>,
    overlay: &'a mut HashMap<[i32; 3], u16>,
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
    fn stronghold_cells(&self) -> Arc<HashMap<(i32, i32), (i32, i32)>> {
        type CellMap = Arc<HashMap<(i32, i32), (i32, i32)>>;
        type Rings = std::sync::Mutex<HashMap<u64, Arc<std::sync::OnceLock<CellMap>>>>;
        static CACHE: std::sync::OnceLock<Rings> = std::sync::OnceLock::new();
        let slot = {
            let mut guard = CACHE
                .get_or_init(Default::default)
                .lock()
                .unwrap_or_else(|error| error.into_inner());
            Arc::clone(
                guard
                    .entry(self.seed)
                    .or_insert_with(|| Arc::new(std::sync::OnceLock::new())),
            )
        };
        Arc::clone(slot.get_or_init(|| {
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
                            let mut pending = self
                                .pending_entities
                                .lock()
                                .unwrap_or_else(|e| e.into_inner());
                            if pending.len() > 4096 {
                                pending.clear();
                            }
                            pending
                                .entry((dimension as u8, x, z))
                                .or_default()
                                .extend(spawned);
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
    ) {
        use super::structure_template::{Mirror, Rotation, Template, transform_state};
        type PiecesCache = std::sync::Mutex<
            HashMap<(u64, u8, &'static str, i32, i32), Option<Arc<Vec<pieces::TemplatePiece>>>>,
        >;
        type TemplateCache = std::sync::Mutex<HashMap<String, Option<Arc<Template>>>>;
        static PIECES_CACHE: std::sync::OnceLock<PiecesCache> = std::sync::OnceLock::new();
        static TEMPLATE_CACHE: std::sync::OnceLock<TemplateCache> = std::sync::OnceLock::new();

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
                    let cached = PIECES_CACHE
                        .get_or_init(Default::default)
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .get(&key)
                        .cloned();
                    let tpl_pieces = match cached {
                        Some(hit) => hit,
                        None => {
                            let built = self
                                .template_pieces(dimension, short, scx, scz)
                                .map(Arc::new);
                            let mut guard = PIECES_CACHE
                                .get_or_init(Default::default)
                                .lock()
                                .unwrap_or_else(|e| e.into_inner());
                            if guard.len() >= 64 {
                                guard.clear();
                            }
                            guard.insert(key, built.clone());
                            built
                        }
                    };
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
                        let cached_tpl = TEMPLATE_CACHE
                            .get_or_init(Default::default)
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .get(&piece.location)
                            .cloned();
                        let tpl = match cached_tpl {
                            Some(hit) => hit,
                            None => {
                                let loaded = Template::load(&piece.location).map(Arc::new);
                                let mut guard = TEMPLATE_CACHE
                                    .get_or_init(Default::default)
                                    .lock()
                                    .unwrap_or_else(|e| e.into_inner());
                                if guard.len() >= 128 {
                                    guard.clear();
                                }
                                guard.insert(piece.location.clone(), loaded.clone());
                                loaded
                            }
                        };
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
                        for (rel, st, _) in tpl.raw_blocks() {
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
                                placed = pieces::apply_rules(placed, piece.ocean_floor, wx, wy, wz);
                                placed = pieces::age_block(placed, piece.mossiness, wx, wy, wz);
                                if !piece.air_pocket
                                    && air_states.contains(&Some(placed))
                                    && Some(before) == water_state
                                {
                                    restore_water.push(idx);
                                }
                            }
                            raw_blocks[idx] = transform_state(placed, rot, mirror);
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
                            {
                                let mut spills = self.portal_spills.lock().unwrap();
                                if spills.len() >= 256 {
                                    spills.clear();
                                }
                                spills.insert((x, z), Arc::new(spill));
                            }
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
    }

    /// The centre chunks of the ruined portal pieces in the 3x3 chunks around `(x, z)`, itself
    /// included.
    fn portal_centres_near(&self, dimension: Dimension, x: i32, z: i32) -> Vec<(i32, i32)> {
        if dimension != Dimension::Overworld {
            return Vec::new();
        }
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
            let mut blocks = terrain.blocks.clone();
            blocks.resize(height_blocks as usize * 256, self.deco.air as u16);
            self.place_template_structures(
                dimension,
                nx,
                nz,
                min_y,
                height_blocks,
                &mut blocks,
                Some(&terrain.floors),
            );
            let spill = self.portal_spills.lock().unwrap().get(&(nx, nz)).cloned();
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
        if let Some(done) = self.portal_terrain.lock().unwrap().get(&(x, z)) {
            return done.clone();
        }
        const HEIGHT_BLOCKS: u32 = 384;
        let min_y = raw.min_y;
        let spills = self.portal_spills_into(Dimension::Overworld, x, z, min_y, HEIGHT_BLOCKS);
        let own = self.has_portal_centre(Dimension::Overworld, x, z);
        let result = if spills.is_empty() && !own {
            raw
        } else {
            let mut blocks = raw.blocks.clone();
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
        let mut cache = self.portal_terrain.lock().unwrap();
        if cache.len() > 256 {
            cache.clear();
        }
        cache.insert((x, z), result.clone());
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
                            procedural_structures::place_swamp_hut(
                                &mut chunk,
                                &mut random,
                                self.seed,
                                scx,
                                scz,
                                gy,
                            );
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
                            procedural_structures::place_ocean_monument(
                                &mut chunk,
                                &mut random,
                                self.seed,
                                scx,
                                scz,
                            );
                        }
                        _ => {}
                    }
                }
            }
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
        type Layouts =
            std::sync::Mutex<HashMap<(u64, bool, i32, i32), Option<Arc<mineshaft::Layout>>>>;
        static CACHE: std::sync::OnceLock<Layouts> = std::sync::OnceLock::new();
        let mut blocked: Vec<u32> = biomes.to_vec();
        blocked.sort_unstable();
        blocked.dedup();
        blocked.retain(|&id| self.biome_name_of(id) == "minecraft:deep_dark");
        let blocking_biome = |bx: i32, by: i32, bz: i32| -> bool {
            if blocked.is_empty() {
                return false;
            }
            let block_y = (by - min_y).max(0);
            let index = (block_y >> 4) as usize * 64
                + (((block_y >> 2) & 3) * 4 + ((bz & 15) >> 2)) as usize * 4
                + ((bx & 15) >> 2) as usize;
            biomes.get(index).is_some_and(|id| blocked.contains(id))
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
                    let key = (self.seed, mesa, cx, cz);
                    let cached = CACHE
                        .get_or_init(Default::default)
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .get(&key)
                        .cloned();
                    let layout = cached.unwrap_or_else(|| {
                        let starts_here = self
                            .spec_start_chunk(spec, cx, cz)
                            .is_some_and(|c| c == (cx, cz))
                            && self
                                .structure_starts(Dimension::Overworld, cx, cz)
                                .is_ok_and(|all| all.iter().any(|(sid, _)| sid == id));
                        let made =
                            starts_here.then(|| Arc::new(self.mineshaft_layout(mesa, cx, cz)));
                        CACHE
                            .get_or_init(Default::default)
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .insert(key, made.clone());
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
        type Layouts = std::sync::Mutex<HashMap<(u64, i32, i32), Arc<Vec<stronghold::Piece>>>>;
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
            let cached = CACHE
                .get_or_init(Default::default)
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get(&key)
                .cloned();
            let pieces = cached.unwrap_or_else(|| {
                let made = Arc::new(stronghold::layout(self.seed, cx, cz, 63, -64));
                CACHE
                    .get_or_init(Default::default)
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .insert(key, made.clone());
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
        type Placed = std::sync::Mutex<HashMap<(u64, i32, i32), Arc<Vec<fortress::PlacedPiece>>>>;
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
                let pieces = {
                    let mut cache = CACHE
                        .get_or_init(Default::default)
                        .lock()
                        .unwrap_or_else(|error| error.into_inner());
                    if cache.len() > 1024 {
                        cache.clear();
                    }
                    cache
                        .entry((self.seed, scx, scz))
                        .or_insert_with(|| Arc::new(fortress::pieces(self.seed, scx, scz)))
                        .clone()
                };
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
            pending_entities: std::sync::Mutex::new(HashMap::new()),
            overworld_features: std::sync::OnceLock::new(),
            nether_features: std::sync::OnceLock::new(),
            end_features: std::sync::OnceLock::new(),
            floors: std::sync::Mutex::new(HashMap::new()),
            portal_spills: std::sync::Mutex::new(HashMap::new()),
            portal_terrain: std::sync::Mutex::new(HashMap::new()),
            prebuilt: std::sync::Mutex::new(HashMap::new()),
            nether_terrain: std::sync::Mutex::new(HashMap::new()),
            zoom_seed: zoom_seed_of(seed),
        }
    }

    /// `Heightmap.OCEAN_FLOOR_WG` of every column of a chunk's raw terrain: the first free y above
    /// the highest block of the `blocks_motion_in_heightmap` tag.
    fn ocean_floor_of(&self, blocks: &[u16], min_y: i32) -> [i32; 256] {
        static BLOCKING: std::sync::OnceLock<Vec<bool>> = std::sync::OnceLock::new();
        let blocking = BLOCKING.get_or_init(|| {
            let members = super::block_tags::members("minecraft:blocks_motion_in_heightmap");
            (0..ferrite_data::blocks::STATE_COUNT)
                .map(|id| {
                    members.as_ref().is_some_and(|set| {
                        ferrite_data::blocks::state(id as u16).is_some_and(|(n, _)| set.contains(n))
                    })
                })
                .collect()
        });
        let layers = blocks.len() / 256;
        let mut out = [min_y; 256];
        for (column, slot) in out.iter_mut().enumerate() {
            for y in (0..layers).rev() {
                if blocking
                    .get(usize::from(blocks[y * 256 + column]))
                    .copied()
                    .unwrap_or(false)
                {
                    *slot = min_y + y as i32 + 1;
                    break;
                }
            }
        }
        out
    }

    /// `Heightmap.WORLD_SURFACE_WG` of every column of a chunk's raw terrain: the first free y
    /// above the highest non-air block.
    fn world_surface_of(&self, blocks: &[u16], min_y: i32) -> [i32; 256] {
        let layers = blocks.len() / 256;
        let mut out = [min_y; 256];
        for (column, slot) in out.iter_mut().enumerate() {
            for y in (0..layers).rev() {
                if !ferrite_data::block_props::get(blocks[y * 256 + column]).is_air {
                    *slot = min_y + y as i32 + 1;
                    break;
                }
            }
        }
        out
    }

    /// The terrain of an overworld chunk, generating it when unseen.
    fn terrain_of(&self, x: i32, z: i32) -> Arc<Terrain> {
        let slot = {
            let mut cache = self.floors.lock().unwrap();
            if cache.len() > 1024 {
                cache.clear();
            }
            Arc::clone(
                cache
                    .entry((x, z))
                    .or_insert_with(|| Arc::new(std::sync::OnceLock::new())),
            )
        };
        Arc::clone(slot.get_or_init(|| {
            let beardifier = self.beardifier_for_chunk(Dimension::Overworld, x, z);
            let mut buffer = Vec::new();
            let (chunk, active) = self.overworld.generate_chunk_into_u16_with(
                x,
                z,
                &mut buffer,
                beardifier.as_ref(),
                true,
            );
            let min_y = chunk.min_y();
            let height = chunk.height_blocks();
            let biomes = chunk_biomes(&chunk);
            let terrain_only = buffer[..active * 4096].to_vec();
            let floors = self.ocean_floor_of(&terrain_only, min_y);
            let mineshaft_entities =
                self.place_mineshafts(x, z, min_y, height, &mut buffer, &floors, &biomes);
            {
                let mut stash = self.prebuilt.lock().unwrap();
                if stash.len() >= 512 {
                    stash.clear();
                }
                stash.insert(
                    (Dimension::Overworld, x, z),
                    Prebuilt {
                        chunk,
                        active,
                        blocks: buffer.clone(),
                        entities: mineshaft_entities,
                        mineshafts_placed: true,
                    },
                );
            }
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
        blocks: Vec<u16>,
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
            blocks,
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
        let slot = {
            let mut cache = self.floors.lock().unwrap();
            if cache.len() > 1024 {
                cache.clear();
            }
            Arc::clone(
                cache
                    .entry((x, z))
                    .or_insert_with(|| Arc::new(std::sync::OnceLock::new())),
            )
        };
        let _ = slot.set(terrain);
    }

    fn generator_for(&self, dimension: Dimension) -> &NoiseChunkGenerator {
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

fn initial_light_from_u16(
    dimension: Dimension,
    chunk: &Chunk,
    raw_blocks: &[u16],
    registry: &RuntimeRegistry,
) -> LightData {
    let count = chunk.sections().len() + 2;
    if dimension != Dimension::Overworld {
        return LightData {
            sky: vec![LightSection::Empty; count],
            block: vec![LightSection::Empty; count],
        };
    }

    let min_y = chunk.min_y();
    let num_sec = chunk.sections().len();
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
    LightData {
        sky,
        block: vec![LightSection::Empty; count],
    }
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
        let mut raw_blocks = RAW_BLOCKS.with(|cell| std::mem::take(&mut *cell.borrow_mut()));
        let mut prebuilt = self.prebuilt.lock().unwrap().remove(&(dimension, x, z));
        if prebuilt.is_none() && dimension == Dimension::Overworld {
            let _ = self.terrain_of(x, z);
            prebuilt = self.prebuilt.lock().unwrap().remove(&(dimension, x, z));
        }
        let mut mineshaft_entities = Vec::new();
        let mineshafts_placed = prebuilt.as_ref().is_some_and(|b| b.mineshafts_placed);
        let (mut chunk, active_sections) = if let Some(built) = prebuilt {
            raw_blocks = built.blocks;
            mineshaft_entities = built.entities;
            (built.chunk, built.active)
        } else {
            let beardifier = self.beardifier_for_chunk(dimension, x, z);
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
        let terrain_floors =
            exact_ores.then(|| self.ocean_floor_of(&raw_blocks[..active_sections * 4096], min_y));
        let terrain_surfaces =
            exact_ores.then(|| self.world_surface_of(&raw_blocks[..active_sections * 4096], min_y));
        if !mineshafts_placed
            && let (Some(biomes), true) = (&own_biomes, dimension == Dimension::Overworld)
        {
            let floors = terrain_floors.unwrap_or_else(|| {
                self.ocean_floor_of(&raw_blocks[..active_sections * 4096], min_y)
            });
            mineshaft_entities =
                self.place_mineshafts(x, z, min_y, height_blocks, &mut raw_blocks, &floors, biomes);
        }
        let terrain_only = exact_ores.then(|| raw_blocks[..active_sections * 4096].to_vec());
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
        let mut cross_chunk_overlay = HashMap::new();
        let shared_ore_host = exact_ores.then(|| {
            let mut seen = HashMap::new();
            if let (Some(blocks_snap), Some(floors), Some(biomes)) =
                (&terrain_only, &terrain_floors, &own_biomes)
            {
                seen.insert(
                    (x, z),
                    self.terrain_from(blocks_snap.clone(), *floors, *floors, min_y, biomes.clone()),
                );
            }
            OreHost {
                generator: self,
                seen: std::cell::RefCell::new(seen),
                last: std::cell::RefCell::new(None),
            }
        });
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
        let pool_features =
            ow_feats.and_then(|ow| ow.vegetation.as_ref().or(ow.surface_structure.as_ref()));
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
        self.place_template_structures(
            dimension,
            x,
            z,
            min_y,
            height_blocks,
            &mut raw_blocks,
            terrain_floors.as_ref(),
        );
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
                    None,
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
            for step_feats in ef {
                step_feats.apply_with_overlay(
                    self.seed,
                    (x, z),
                    min_y,
                    height_blocks as i32,
                    &mut raw_blocks,
                    &host,
                    None,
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
        chunk.compute_heightmaps_from_u16(
            &raw_blocks[..final_sections * 4096],
            self.registry.as_ref(),
        );
        let light = initial_light_from_u16(
            dimension,
            &chunk,
            &raw_blocks[..final_sections * 4096],
            self.registry.as_ref(),
        );
        RAW_BLOCKS.with(|cell| {
            *cell.borrow_mut() = raw_blocks;
        });

        Ok(Generated { chunk, light })
    }

    fn take_structure_entities(&self, dimension: Dimension, x: i32, z: i32) -> Vec<Compound> {
        self.pending_entities
            .lock()
            .unwrap_or_else(|e| e.into_inner())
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
            let Some((scx, scz)) = self.spec_start_chunk(spec, rx, rz) else {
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
            let [min_x, min_y, min_z, max_x, max_y, max_z] = structure_bounds(spec, scx, scz);
            if (min_x..=max_x).contains(&x)
                && (min_y..=max_y).contains(&y)
                && (min_z..=max_z).contains(&z)
            {
                return Ok(true);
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
            for dy in 0..trunk_height {
                for (dx, dz) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    blocks.push(([x + dx, y + dy, z + dz], log));
                }
            }
            for dy in (trunk_height - 2)..=trunk_height {
                for dx in -1..=2 {
                    for dz in -1..=2 {
                        if dy < trunk_height && (dx == 0 || dx == 1) && (dz == 0 || dz == 1) {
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
            for dx in -1..=1 {
                for dz in -1..=1 {
                    if (dx, dz) != (0, 0) {
                        blocks.push(([x + dx, y + trunk_height - 2, z + dz], leaves));
                        blocks.push(([x + dx, y + trunk_height - 1, z + dz], leaves));
                    }
                    blocks.push(([x + dx, y + trunk_height, z + dz], leaves));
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
            bare.prebuilt.lock().unwrap().insert(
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

    /// Air/solid mismatches around an oracle stronghold, outside its piece boxes (whose blocks are
    /// not generated yet). `STRONGHOLD_CHUNK=cx,cz`, regions in `FERRITE_OVERWORLD_REGIONS`.
    #[test]
    #[ignore = "needs an oracle world"]
    fn debug_stronghold_terrain() {
        let files = std::env::var("FERRITE_OVERWORLD_REGIONS").unwrap();
        let at = std::env::var("STRONGHOLD_CHUNK").unwrap();
        let (sx, sz): (i32, i32) = {
            let mut it = at.split(',').map(|v| v.parse().unwrap());
            (it.next().unwrap(), it.next().unwrap())
        };
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vanilla/26.3/generated");
        let registry = Arc::new(RuntimeRegistry::load(&base).unwrap());
        let g = RustGenerator::with_vanilla_data(777, Arc::clone(&registry), &base);
        let boxes: Vec<[i32; 6]> = stronghold::layout(777, sx, sz, 63, -64)
            .iter()
            .map(|p| p.bounds)
            .collect();
        let (mut total, mut wrong) = (0usize, 0usize);
        let mut regions = HashMap::new();
        for file in files.split(',') {
            let name = Path::new(file)
                .file_name()
                .unwrap()
                .to_string_lossy()
                .into_owned();
            let parts: Vec<&str> = name.trim_end_matches(".mca").split('.').collect();
            let (rx, rz): (i32, i32) = (parts[1].parse().unwrap(), parts[2].parse().unwrap());
            regions.insert(
                (rx, rz),
                ferrite_world::RegionFile::open(Path::new(file), rx, rz).unwrap(),
            );
        }
        let is_air = |c: &ferrite_world::Chunk, x: u8, y: i32, z: u8| {
            c.block(x, y, z)
                .and_then(|s| ferrite_data::blocks::state(s as u16))
                .is_none_or(|(n, _)| n.ends_with("air") || n.ends_with("water"))
        };
        for cz in sz - 6..=sz + 6 {
            for cx in sx - 6..=sx + 6 {
                let Some(region) = regions.get(&(cx.div_euclid(32), cz.div_euclid(32))) else {
                    continue;
                };
                let Ok(Some(bytes)) = region.read_chunk(cx, cz) else {
                    continue;
                };
                let (_, tag) = ferrite_nbt::binary::read_named(&bytes).unwrap();
                if !matches!(&tag, Tag::Compound(c)
                    if matches!(c.get("Status"), Some(Tag::String(s)) if s.ends_with("full")))
                {
                    continue;
                }
                let van = ferrite_world::chunk_from_nbt(&tag, -64, 384, registry.as_ref()).unwrap();
                let ours = g.generate(Dimension::Overworld, cx, cz).unwrap().chunk;
                for z in 0..16u8 {
                    for x in 0..16u8 {
                        for y in -60..50 {
                            let (wx, wz) = (cx * 16 + i32::from(x), cz * 16 + i32::from(z));
                            if boxes.iter().any(|b| {
                                wx >= b[0] - 1
                                    && wx <= b[3] + 1
                                    && y >= b[1] - 1
                                    && y <= b[4] + 1
                                    && wz >= b[2] - 1
                                    && wz <= b[5] + 1
                            }) {
                                continue;
                            }
                            total += 1;
                            wrong += usize::from(is_air(&van, x, y, z) != is_air(&ours, x, y, z));
                        }
                    }
                }
            }
        }
        eprintln!("DBGSTERRAIN total {total} wrong {wrong}");
    }

    /// Compares the ore-class blocks (ores, granite, diorite, andesite, tuff, gravel, dirt) of
    /// the full chunks around `ORE_CHUNK=cx,cz` (radius `ORE_RADIUS`, default 6) with an oracle
    /// world. Regions in `FERRITE_OVERWORLD_REGIONS`.
    #[test]
    #[ignore = "needs an oracle world"]
    fn debug_ore_blocks() {
        let files = std::env::var("FERRITE_OVERWORLD_REGIONS").unwrap();
        let at = std::env::var("ORE_CHUNK").unwrap();
        let radius: i32 = std::env::var("ORE_RADIUS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(6);
        let (sx, sz): (i32, i32) = {
            let mut it = at.split(',').map(|v| v.parse().unwrap());
            (it.next().unwrap(), it.next().unwrap())
        };
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vanilla/26.3/generated");
        let registry = Arc::new(RuntimeRegistry::load(&base).unwrap());
        let g = RustGenerator::with_vanilla_data(777, Arc::clone(&registry), &base);
        let mut regions = HashMap::new();
        for file in files.split(',') {
            let name = Path::new(file)
                .file_name()
                .unwrap()
                .to_string_lossy()
                .into_owned();
            let parts: Vec<&str> = name.trim_end_matches(".mca").split('.').collect();
            let (rx, rz): (i32, i32) = (parts[1].parse().unwrap(), parts[2].parse().unwrap());
            regions.insert(
                (rx, rz),
                ferrite_world::RegionFile::open(Path::new(file), rx, rz).unwrap(),
            );
        }
        let is_ore = |name: &str| {
            name.ends_with("_ore")
                || matches!(
                    name,
                    "granite" | "diorite" | "andesite" | "tuff" | "gravel" | "dirt" | "clay"
                )
        };
        let name_of = |c: &ferrite_world::Chunk, x: u8, y: i32, z: u8| {
            c.block(x, y, z)
                .and_then(|s| ferrite_data::blocks::state(s as u16))
                .map_or_else(
                    || "?".to_owned(),
                    |(n, _)| n.trim_start_matches("minecraft:").to_owned(),
                )
        };
        {
            let (mut chunks, mut vanilla_n, mut ours_n, mut both) =
                (0usize, 0usize, 0usize, 0usize);
            let mut per_kind: HashMap<String, (usize, usize, usize)> = HashMap::new();
            for cz in sz - radius..=sz + radius {
                for cx in sx - radius..=sx + radius {
                    let Some(region) = regions.get(&(cx.div_euclid(32), cz.div_euclid(32))) else {
                        continue;
                    };
                    let Ok(Some(bytes)) = region.read_chunk(cx, cz) else {
                        continue;
                    };
                    let (_, tag) = ferrite_nbt::binary::read_named(&bytes).unwrap();
                    if !matches!(&tag, Tag::Compound(c)
                        if matches!(c.get("Status"), Some(Tag::String(s)) if s.ends_with("full")))
                    {
                        continue;
                    }
                    chunks += 1;
                    let van =
                        ferrite_world::chunk_from_nbt(&tag, -64, 384, registry.as_ref()).unwrap();
                    let ours = g.generate(Dimension::Overworld, cx, cz).unwrap().chunk;
                    for z in 0..16u8 {
                        for x in 0..16u8 {
                            for y in -60..100 {
                                let (a, b) = (name_of(&van, x, y, z), name_of(&ours, x, y, z));
                                let (va, ob) = (is_ore(&a), is_ore(&b));
                                if va {
                                    vanilla_n += 1;
                                    per_kind.entry(a.clone()).or_default().0 += 1;
                                }
                                if ob {
                                    ours_n += 1;
                                    per_kind.entry(b.clone()).or_default().1 += 1;
                                }
                                if va && a == b {
                                    both += 1;
                                    per_kind.entry(a).or_default().2 += 1;
                                }
                            }
                        }
                    }
                }
            }
            let mut kinds: Vec<_> = per_kind.into_iter().collect();
            kinds.sort();
            for (name, (v, o, m)) in kinds {
                eprintln!("ORE {name:28} vanilla {v:6} ours {o:6} same {m:6}");
            }
            eprintln!("ORE chunks {chunks} vanilla {vanilla_n} ours {ours_n} same {both}");
        }
    }

    /// Per block name: oracle count, our count and same-cell count over the full chunks around
    /// `HIST_CHUNK=cx,cz` (radius `HIST_RADIUS`, default 4), y -64..320. Regions in
    /// `FERRITE_OVERWORLD_REGIONS`.
    #[test]
    #[ignore = "needs an oracle world"]
    fn debug_block_histogram() {
        let files = std::env::var("FERRITE_OVERWORLD_REGIONS").unwrap();
        let at = std::env::var("HIST_CHUNK").unwrap_or_else(|_| "0,0".to_owned());
        let radius: i32 = std::env::var("HIST_RADIUS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(4);
        let (sx, sz): (i32, i32) = {
            let mut it = at.split(',').map(|v| v.parse().unwrap());
            (it.next().unwrap(), it.next().unwrap())
        };
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vanilla/26.3/generated");
        let registry = Arc::new(RuntimeRegistry::load(&base).unwrap());
        let g = RustGenerator::with_vanilla_data(777, Arc::clone(&registry), &base);
        let mut regions = HashMap::new();
        for file in files.split(',') {
            let name = Path::new(file)
                .file_name()
                .unwrap()
                .to_string_lossy()
                .into_owned();
            let parts: Vec<&str> = name.trim_end_matches(".mca").split('.').collect();
            let (rx, rz): (i32, i32) = (parts[1].parse().unwrap(), parts[2].parse().unwrap());
            regions.insert(
                (rx, rz),
                ferrite_world::RegionFile::open(Path::new(file), rx, rz).unwrap(),
            );
        }
        let mut per_kind: HashMap<String, (usize, usize, usize)> = HashMap::new();
        let mut chunks = 0usize;
        let mut confusion: HashMap<(String, String), usize> = HashMap::new();
        for cz in sz - radius..=sz + radius {
            for cx in sx - radius..=sx + radius {
                let Some(region) = regions.get(&(cx.div_euclid(32), cz.div_euclid(32))) else {
                    continue;
                };
                let Ok(Some(bytes)) = region.read_chunk(cx, cz) else {
                    continue;
                };
                let (_, tag) = ferrite_nbt::binary::read_named(&bytes).unwrap();
                if !matches!(&tag, Tag::Compound(c)
                    if matches!(c.get("Status"), Some(Tag::String(s)) if s.ends_with("full")))
                {
                    continue;
                }
                chunks += 1;
                let van = ferrite_world::chunk_from_nbt(&tag, -64, 384, registry.as_ref()).unwrap();
                let ours = g.generate(Dimension::Overworld, cx, cz).unwrap().chunk;
                for z in 0..16u8 {
                    for x in 0..16u8 {
                        for y in -64..320 {
                            let (sa, sb) = (van.block(x, y, z), ours.block(x, y, z));
                            let nm = |s: Option<u32>| {
                                s.and_then(|s| ferrite_data::blocks::state(s as u16))
                                    .map_or_else(
                                        || "?".to_owned(),
                                        |(n, _)| n.trim_start_matches("minecraft:").to_owned(),
                                    )
                            };
                            let (a, b) = (nm(sa), nm(sb));
                            if a != b && (a == "cave_air" || b == "cave_air") {
                                *confusion.entry((a.clone(), b.clone())).or_default() += 1;
                            }
                            per_kind.entry(a.clone()).or_default().0 += 1;
                            per_kind.entry(b.clone()).or_default().1 += 1;
                            if a == b {
                                per_kind.entry(a).or_default().2 += 1;
                            }
                        }
                    }
                }
            }
        }
        let mut kinds: Vec<_> = per_kind.into_iter().collect();
        kinds.sort_by_key(|(_, (v, o, m))| std::cmp::Reverse(v.abs_diff(*o) + (v - m)));
        for (name, (v, o, m)) in kinds {
            if name == "air" || v + o < 20 {
                continue;
            }
            eprintln!("HIST {name:32} oracle {v:8} ours {o:8} same {m:8}");
        }
        let mut conf: Vec<_> = confusion.into_iter().collect();
        conf.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
        for ((a, b), n) in conf.into_iter().take(12) {
            eprintln!("HIST cave_air-diff oracle {a} ours {b}: {n}");
        }
        eprintln!("HIST chunks {chunks}");
    }

    /// Compares the underground water and lava blocks of the full chunks around
    /// `SPRING_CHUNK=cx,cz` (radius `SPRING_RADIUS`, default 3) with an oracle world. Only blocks
    /// below the column's first non-fluid block are counted, so the sea is left out. Regions in
    /// `FERRITE_OVERWORLD_REGIONS`.
    #[test]
    #[ignore = "needs an oracle world"]
    fn debug_spring_blocks() {
        let files = std::env::var("FERRITE_OVERWORLD_REGIONS").unwrap();
        let at = std::env::var("SPRING_CHUNK").unwrap();
        let radius: i32 = std::env::var("SPRING_RADIUS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(3);
        let (sx, sz): (i32, i32) = {
            let mut it = at.split(',').map(|v| v.parse().unwrap());
            (it.next().unwrap(), it.next().unwrap())
        };
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vanilla/26.3/generated");
        let registry = Arc::new(RuntimeRegistry::load(&base).unwrap());
        let g = RustGenerator::with_vanilla_data(777, Arc::clone(&registry), &base);
        let mut regions = HashMap::new();
        for file in files.split(',') {
            let name = Path::new(file)
                .file_name()
                .unwrap()
                .to_string_lossy()
                .into_owned();
            let parts: Vec<&str> = name.trim_end_matches(".mca").split('.').collect();
            let (rx, rz): (i32, i32) = (parts[1].parse().unwrap(), parts[2].parse().unwrap());
            regions.insert(
                (rx, rz),
                ferrite_world::RegionFile::open(Path::new(file), rx, rz).unwrap(),
            );
        }
        let name_of = |c: &ferrite_world::Chunk, x: u8, y: i32, z: u8| {
            c.block(x, y, z)
                .and_then(|s| ferrite_data::blocks::state(s as u16))
                .map_or_else(
                    || "?".to_owned(),
                    |(n, _)| n.trim_start_matches("minecraft:").to_owned(),
                )
        };
        let fluid = |name: &str| matches!(name, "water" | "lava");
        // A spring is a single fluid block: it touches no other block of its fluid.
        let isolated = |c: &ferrite_world::Chunk, x: u8, y: i32, z: u8, name: &str| {
            [
                (i32::from(x) - 1, y, i32::from(z)),
                (i32::from(x) + 1, y, i32::from(z)),
                (i32::from(x), y - 1, i32::from(z)),
                (i32::from(x), y + 1, i32::from(z)),
                (i32::from(x), y, i32::from(z) - 1),
                (i32::from(x), y, i32::from(z) + 1),
            ]
            .iter()
            .all(|&(nx, ny, nz)| {
                !(0..16).contains(&nx)
                    || !(0..16).contains(&nz)
                    || name_of(c, nx as u8, ny, nz as u8) != name
            })
        };
        let mut chunks = 0usize;
        let mut per_kind: HashMap<String, (usize, usize, usize)> = HashMap::new();
        let mut isolated_kind: HashMap<String, (usize, usize, usize)> = HashMap::new();
        // Springs whose whole 3x3x3 neighbourhood is identical in both worlds: a placement bug
        // would show up here, a terrain difference would not.
        let mut local: HashMap<String, (usize, usize)> = HashMap::new();
        for cz in sz - radius..=sz + radius {
            for cx in sx - radius..=sx + radius {
                let Some(region) = regions.get(&(cx.div_euclid(32), cz.div_euclid(32))) else {
                    continue;
                };
                let Ok(Some(bytes)) = region.read_chunk(cx, cz) else {
                    continue;
                };
                let (_, tag) = ferrite_nbt::binary::read_named(&bytes).unwrap();
                if !matches!(&tag, Tag::Compound(c)
                    if matches!(c.get("Status"), Some(Tag::String(s)) if s.ends_with("full")))
                {
                    continue;
                }
                chunks += 1;
                let van = ferrite_world::chunk_from_nbt(&tag, -64, 384, registry.as_ref()).unwrap();
                let ours = g.generate(Dimension::Overworld, cx, cz).unwrap().chunk;
                for z in 0..16u8 {
                    for x in 0..16u8 {
                        // The ocean floor: the first non-air, non-fluid block from the top.
                        let mut floor = van.min_y();
                        for y in (van.min_y()..van.min_y() + 320).rev() {
                            let name = name_of(&van, x, y, z);
                            if name != "?"
                                && name != "air"
                                && name != "cave_air"
                                && name != "void_air"
                                && !fluid(&name)
                            {
                                floor = y + 1;
                                break;
                            }
                        }
                        for y in van.min_y()..floor {
                            let (a, b) = (name_of(&van, x, y, z), name_of(&ours, x, y, z));
                            if fluid(&a) {
                                per_kind.entry(a.clone()).or_default().0 += 1;
                            }
                            if fluid(&b) {
                                per_kind.entry(b.clone()).or_default().1 += 1;
                            }
                            if a == b && fluid(&a) {
                                per_kind.entry(a.clone()).or_default().2 += 1;
                            }
                            if fluid(&a) && isolated(&van, x, y, z, &a) {
                                isolated_kind.entry(a.clone()).or_default().0 += 1;
                            }
                            if fluid(&b) && isolated(&ours, x, y, z, &b) {
                                isolated_kind.entry(b.clone()).or_default().1 += 1;
                            }
                            if a == b
                                && fluid(&a)
                                && isolated(&van, x, y, z, &a)
                                && isolated(&ours, x, y, z, &b)
                            {
                                isolated_kind.entry(a.clone()).or_default().2 += 1;
                            }
                            if fluid(&a) && isolated(&van, x, y, z, &a) {
                                let mut same_area = true;
                                'area: for dy in -1..=1i32 {
                                    for dz in -1..=1i32 {
                                        for dx in -1..=1i32 {
                                            // The spring block itself is what is being judged.
                                            if dx == 0 && dy == 0 && dz == 0 {
                                                continue;
                                            }
                                            let nx = i32::from(x) + dx;
                                            let nz = i32::from(z) + dz;
                                            if !(0..16).contains(&nx) || !(0..16).contains(&nz) {
                                                continue;
                                            }
                                            if name_of(&van, nx as u8, y + dy, nz as u8)
                                                != name_of(&ours, nx as u8, y + dy, nz as u8)
                                            {
                                                same_area = false;
                                                break 'area;
                                            }
                                        }
                                    }
                                }
                                let entry = local.entry(a.clone()).or_default();
                                if same_area {
                                    entry.0 += 1;
                                    entry.1 += usize::from(b == a);
                                }
                            }
                        }
                    }
                }
            }
        }
        let mut kinds: Vec<_> = per_kind.into_iter().collect();
        kinds.sort();
        for (name, (v, o, m)) in kinds {
            eprintln!("SPRING {name:8} vanilla {v:6} ours {o:6} same {m:6}");
        }
        let mut kinds: Vec<_> = isolated_kind.into_iter().collect();
        kinds.sort();
        for (name, (v, o, m)) in kinds {
            eprintln!("SPRING {name:8} isolated vanilla {v:5} ours {o:5} same {m:5}");
        }
        let mut kinds: Vec<_> = local.into_iter().collect();
        kinds.sort();
        for (name, (same_area, placed)) in kinds {
            eprintln!("SPRING {name:8} local-same {same_area:5} placed {placed:5}");
        }
        eprintln!("SPRING chunks {chunks}");
    }

    #[test]
    #[ignore = "needs an oracle world"]
    fn debug_lake_blocks() {
        let files = std::env::var("FERRITE_OVERWORLD_REGIONS").unwrap();
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vanilla/26.3/generated");
        let registry = Arc::new(RuntimeRegistry::load(&base).unwrap());
        let g = RustGenerator::with_vanilla_data(777, Arc::clone(&registry), &base);
        let mut regions = HashMap::new();
        for file in files.split(',') {
            let name = Path::new(file)
                .file_name()
                .unwrap()
                .to_string_lossy()
                .into_owned();
            let parts: Vec<&str> = name.trim_end_matches(".mca").split('.').collect();
            let (rx, rz): (i32, i32) = (parts[1].parse().unwrap(), parts[2].parse().unwrap());
            regions.insert(
                (rx, rz),
                ferrite_world::RegionFile::open(Path::new(file), rx, rz).unwrap(),
            );
        }
        let coords: Vec<(i32, i32)> = if let Ok(at) = std::env::var("LAKE_CHUNK") {
            let radius: i32 = std::env::var("LAKE_RADIUS")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(3);
            let mut it = at.split(',').map(|v| v.parse::<i32>().unwrap());
            let (sx, sz) = (it.next().unwrap(), it.next().unwrap());
            (sz - radius..=sz + radius)
                .flat_map(|cz| (sx - radius..=sx + radius).map(move |cx| (cx, cz)))
                .collect()
        } else {
            let mut keys: Vec<_> = regions.keys().copied().collect();
            keys.sort();
            keys.into_iter()
                .flat_map(|(rx, rz)| {
                    (0..32).flat_map(move |lz| (0..32).map(move |lx| (rx * 32 + lx, rz * 32 + lz)))
                })
                .collect()
        };
        let is_lava = |c: &ferrite_world::Chunk, x: u8, y: i32, z: u8| {
            c.block(x, y, z)
                .and_then(|s| ferrite_data::blocks::state(s as u16))
                .is_some_and(|(n, _)| n == "minecraft:lava")
        };
        let is_stone = |c: &ferrite_world::Chunk, x: u8, y: i32, z: u8| {
            c.block(x, y, z)
                .and_then(|s| ferrite_data::blocks::state(s as u16))
                .is_some_and(|(n, _)| n == "minecraft:stone")
        };
        let adj_lava = |c: &ferrite_world::Chunk, x: u8, y: i32, z: u8| {
            [
                (i32::from(x) - 1, y, i32::from(z)),
                (i32::from(x) + 1, y, i32::from(z)),
                (i32::from(x), y - 1, i32::from(z)),
                (i32::from(x), y + 1, i32::from(z)),
                (i32::from(x), y, i32::from(z) - 1),
                (i32::from(x), y, i32::from(z) + 1),
            ]
            .iter()
            .any(|&(nx, ny, nz)| {
                (0..16).contains(&nx) && (0..16).contains(&nz) && is_lava(c, nx as u8, ny, nz as u8)
            })
        };
        let mut chunks = 0usize;
        let mut lava_totals = (0usize, 0usize, 0usize);
        let mut rim_totals = (0usize, 0usize, 0usize);
        for (cx, cz) in coords {
            let Some(region) = regions.get(&(cx.div_euclid(32), cz.div_euclid(32))) else {
                continue;
            };
            let Ok(Some(bytes)) = region.read_chunk(cx, cz) else {
                continue;
            };
            let (_, tag) = ferrite_nbt::binary::read_named(&bytes).unwrap();
            if !matches!(&tag, Tag::Compound(c)
                if matches!(c.get("Status"), Some(Tag::String(s)) if s.ends_with("full")))
            {
                continue;
            }
            chunks += 1;
            let van = ferrite_world::chunk_from_nbt(&tag, -64, 384, registry.as_ref()).unwrap();
            // Quick scan: only generate chunks that might have lava above deep aquifer y=-54, or
            // always generate when a small window was requested.
            let mut van_has_lake = false;
            'scan: for y in -53..van.min_y() + 320 {
                for z in 0..16u8 {
                    for x in 0..16u8 {
                        if is_lava(&van, x, y, z) && adj_lava(&van, x, y, z) {
                            van_has_lake = true;
                            break 'scan;
                        }
                    }
                }
            }
            if !van_has_lake
                && std::env::var("LAKE_CHUNK").is_err()
                && std::env::var("LAKE_ALL").is_err()
            {
                continue;
            }
            let ours = g.generate(Dimension::Overworld, cx, cz).unwrap().chunk;
            let mut c_lava = (0usize, 0usize, 0usize);
            let mut c_rim = (0usize, 0usize, 0usize);
            for y in -53..van.min_y() + 320 {
                for z in 0..16u8 {
                    for x in 0..16u8 {
                        let vl = is_lava(&van, x, y, z) && adj_lava(&van, x, y, z);
                        let ol = is_lava(&ours, x, y, z) && adj_lava(&ours, x, y, z);
                        c_lava.0 += usize::from(vl);
                        c_lava.1 += usize::from(ol);
                        c_lava.2 += usize::from(vl && ol);
                        let vr = !vl && adj_lava(&van, x, y, z) && is_stone(&van, x, y, z);
                        let or = !ol && adj_lava(&ours, x, y, z) && is_stone(&ours, x, y, z);
                        c_rim.0 += usize::from(vr);
                        c_rim.1 += usize::from(or);
                        c_rim.2 += usize::from(vr && or);
                    }
                }
            }
            lava_totals.0 += c_lava.0;
            lava_totals.1 += c_lava.1;
            lava_totals.2 += c_lava.2;
            rim_totals.0 += c_rim.0;
            rim_totals.1 += c_rim.1;
            rim_totals.2 += c_rim.2;
            if c_lava.0 > 0 || c_lava.1 > 0 {
                eprintln!(
                    "LAKE chunk ({cx:4},{cz:4}) lava {}/{}/{} stone_rim {}/{}/{}",
                    c_lava.0, c_lava.1, c_lava.2, c_rim.0, c_rim.1, c_rim.2
                );
            }
        }
        eprintln!(
            "LAKE lava      vanilla {:6} ours {:6} same {:6}",
            lava_totals.0, lava_totals.1, lava_totals.2
        );
        eprintln!(
            "LAKE stone_rim vanilla {:6} ours {:6} same {:6}",
            rim_totals.0, rim_totals.1, rim_totals.2
        );
        eprintln!("LAKE chunks {chunks}");
    }

    #[test]
    #[ignore = "needs an oracle world"]
    fn debug_iceberg_blocks() {
        let files = std::env::var("FERRITE_OVERWORLD_REGIONS").unwrap();
        let at = std::env::var("ICEBERG_CHUNK").unwrap_or_else(|_| "-12,86".to_owned());
        let radius: i32 = std::env::var("ICEBERG_RADIUS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(4);
        let (sx, sz): (i32, i32) = {
            let mut it = at.split(',').map(|v| v.parse().unwrap());
            (it.next().unwrap(), it.next().unwrap())
        };
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vanilla/26.3/generated");
        let registry = Arc::new(RuntimeRegistry::load(&base).unwrap());
        let g = RustGenerator::with_vanilla_data(777, Arc::clone(&registry), &base);
        let mut regions = HashMap::new();
        for file in files.split(',') {
            let name = Path::new(file)
                .file_name()
                .unwrap()
                .to_string_lossy()
                .into_owned();
            let parts: Vec<&str> = name.trim_end_matches(".mca").split('.').collect();
            let (rx, rz): (i32, i32) = (parts[1].parse().unwrap(), parts[2].parse().unwrap());
            regions.insert(
                (rx, rz),
                ferrite_world::RegionFile::open(Path::new(file), rx, rz).unwrap(),
            );
        }
        let name_of = |c: &ferrite_world::Chunk, x: u8, y: i32, z: u8| {
            c.block(x, y, z)
                .and_then(|s| ferrite_data::blocks::state(s as u16))
                .map_or("?", |(n, _)| n.trim_start_matches("minecraft:"))
        };
        let mut chunks = 0usize;
        let mut totals: HashMap<&'static str, (usize, usize, usize)> = HashMap::new();
        for cz in sz - radius..=sz + radius {
            for cx in sx - radius..=sx + radius {
                let Some(region) = regions.get(&(cx.div_euclid(32), cz.div_euclid(32))) else {
                    continue;
                };
                let Ok(Some(bytes)) = region.read_chunk(cx, cz) else {
                    continue;
                };
                let (_, tag) = ferrite_nbt::binary::read_named(&bytes).unwrap();
                if !matches!(&tag, Tag::Compound(c)
                    if matches!(c.get("Status"), Some(Tag::String(s)) if s.ends_with("full")))
                {
                    continue;
                }
                chunks += 1;
                let van = ferrite_world::chunk_from_nbt(&tag, -64, 384, registry.as_ref()).unwrap();
                let ours = g.generate(Dimension::Overworld, cx, cz).unwrap().chunk;
                let mut c_packed = (0usize, 0usize, 0usize);
                for y in 40..110 {
                    for z in 0..16u8 {
                        for x in 0..16u8 {
                            let (a, b) = (name_of(&van, x, y, z), name_of(&ours, x, y, z));
                            for target in ["packed_ice", "blue_ice", "snow_block", "ice", "snow"] {
                                let e = totals.entry(target).or_default();
                                if a == target {
                                    e.0 += 1;
                                }
                                if b == target {
                                    e.1 += 1;
                                }
                                if a == target && b == target {
                                    e.2 += 1;
                                }
                            }
                            if a == "packed_ice" {
                                c_packed.0 += 1;
                            }
                            if b == "packed_ice" {
                                c_packed.1 += 1;
                            }
                            if a == "packed_ice" && b == "packed_ice" {
                                c_packed.2 += 1;
                            }
                        }
                    }
                }
                if c_packed.0 > 0 || c_packed.1 > 0 {
                    eprintln!(
                        "ICEBERG chunk ({cx:4},{cz:4}) packed_ice {}/{}/{}",
                        c_packed.0, c_packed.1, c_packed.2
                    );
                }
            }
        }
        for target in ["packed_ice", "blue_ice", "snow_block", "ice", "snow"] {
            let (v, o, m) = totals.get(target).copied().unwrap_or_default();
            eprintln!("ICEBERG {target:10} vanilla {v:6} ours {o:6} same {m:6}");
        }
        eprintln!("ICEBERG chunks {chunks}");
    }

    #[test]
    #[ignore = "needs an oracle world"]
    fn debug_ijk_and_veg() {
        let ow_files = std::env::var("FERRITE_OVERWORLD_REGIONS").unwrap();
        let nether_files = std::env::var("FERRITE_NETHER_REGIONS").unwrap();
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vanilla/26.3/generated");
        let registry = Arc::new(RuntimeRegistry::load(&base).unwrap());
        let g = RustGenerator::with_vanilla_data(777, Arc::clone(&registry), &base);
        let load_regions = |files: &str| {
            let mut map = HashMap::new();
            for file in files.split(',') {
                let name = Path::new(file)
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .into_owned();
                let parts: Vec<&str> = name.trim_end_matches(".mca").split('.').collect();
                let (rx, rz): (i32, i32) = (parts[1].parse().unwrap(), parts[2].parse().unwrap());
                map.insert(
                    (rx, rz),
                    ferrite_world::RegionFile::open(Path::new(file), rx, rz).unwrap(),
                );
            }
            map
        };
        let ow_regions = load_regions(&ow_files);
        let nether_regions = load_regions(&nether_files);
        let name_of = |c: &ferrite_world::Chunk, x: u8, y: i32, z: u8| {
            c.block(x, y, z)
                .and_then(|s| ferrite_data::blocks::state(s as u16))
                .map_or("?", |(n, _)| n.trim_start_matches("minecraft:"))
        };

        // --- E & F: Vegetation + Trees on 38,22 radius 3 (49 chunks) ---
        let veg_targets = [
            "short_grass",
            "tall_grass",
            "dandelion",
            "poppy",
            "oak_log",
            "oak_leaves",
            "birch_log",
            "birch_leaves",
            "spruce_log",
            "spruce_leaves",
        ];
        let mut veg_counts: HashMap<&str, (usize, usize, usize)> = HashMap::new();
        for cz in 19i32..=25 {
            for cx in 35i32..=41 {
                let Some(region) = ow_regions.get(&(cx.div_euclid(32), cz.div_euclid(32))) else {
                    continue;
                };
                let Ok(Some(bytes)) = region.read_chunk(cx, cz) else {
                    continue;
                };
                let (_, tag) = ferrite_nbt::binary::read_named(&bytes).unwrap();
                let van = ferrite_world::chunk_from_nbt(&tag, -64, 384, registry.as_ref()).unwrap();
                let ours = g.generate(Dimension::Overworld, cx, cz).unwrap().chunk;
                for y in 50..160 {
                    for z in 0..16u8 {
                        for x in 0..16u8 {
                            let (a, b) = (name_of(&van, x, y, z), name_of(&ours, x, y, z));
                            for &t in &veg_targets {
                                let e = veg_counts.entry(t).or_default();
                                if a == t {
                                    e.0 += 1;
                                }
                                if b == t {
                                    e.1 += 1;
                                }
                                if a == t && b == t {
                                    e.2 += 1;
                                }
                            }
                        }
                    }
                }
            }
        }
        for t in veg_targets {
            let (v, o, m) = veg_counts.get(t).copied().unwrap_or_default();
            eprintln!("VEG {t:14} vanilla {v:6} ours {o:6} same {m:6}");
        }

        // --- J: Surface ±1 columns on 37..=40, 21..=24 (no-feature terrain vs full) ---
        let g_no_feat = RustGenerator::with_vanilla_data(777, Arc::clone(&registry), &base);
        let _ = g_no_feat.overworld_features.set(OverworldFeatures {
            lake: None,
            geode: None,
            underground_structure: None,
            surface_structure: None,
            ore: None,
            underground_decoration: None,
            spring: None,
            vegetation: None,
            top_layer: None,
        });
        let (mut j_total, mut j_diff_full, mut j_diff_nofeat, mut j_pm1_nofeat) =
            (0usize, 0usize, 0usize, 0usize);
        for cz in 21i32..=24 {
            for cx in 37i32..=40 {
                if (cx, cz) == (38, 22) {
                    continue;
                }
                let Some(region) = ow_regions.get(&(cx.div_euclid(32), cz.div_euclid(32))) else {
                    continue;
                };
                let Ok(Some(bytes)) = region.read_chunk(cx, cz) else {
                    continue;
                };
                let (_, tag) = ferrite_nbt::binary::read_named(&bytes).unwrap();
                let van = ferrite_world::chunk_from_nbt(&tag, -64, 384, registry.as_ref()).unwrap();
                let full = g.generate(Dimension::Overworld, cx, cz).unwrap().chunk;
                let nof = g_no_feat
                    .generate(Dimension::Overworld, cx, cz)
                    .unwrap()
                    .chunk;
                let tv = top_stone_columns(&van, registry.as_ref());
                let tf = top_stone_columns(&full, registry.as_ref());
                let tn = top_stone_columns(&nof, registry.as_ref());
                for i in 0..256 {
                    j_total += 1;
                    if tv[i] != tf[i] {
                        j_diff_full += 1;
                    }
                    if tv[i] != tn[i] {
                        j_diff_nofeat += 1;
                        if (tv[i] - tn[i]).abs() == 1 {
                            j_pm1_nofeat += 1;
                        }
                    }
                }
            }
        }
        eprintln!(
            "TASK_J total {j_total} diff_full {j_diff_full} diff_no_feat {j_diff_nofeat} pm1_no_feat {j_pm1_nofeat} feature_only {}",
            j_diff_full.saturating_sub(j_diff_nofeat)
        );

        // --- K: Village chunk (38, 22) coal_ore breakdown ---
        if let Some(region) = ow_regions.get(&(38i32.div_euclid(32), 22i32.div_euclid(32)))
            && let Ok(Some(bytes)) = region.read_chunk(38, 22)
        {
            let (_, tag) = ferrite_nbt::binary::read_named(&bytes).unwrap();
            let van = ferrite_world::chunk_from_nbt(&tag, -64, 384, registry.as_ref()).unwrap();
            let ours = g.generate(Dimension::Overworld, 38, 22).unwrap().chunk;
            let (mut vc, mut oc, mut mc) = (0, 0, 0);
            let mut van_only_ours_block: HashMap<&str, usize> = HashMap::new();
            let mut ours_only_van_block: HashMap<&str, usize> = HashMap::new();
            for y in -64..256 {
                for z in 0..16u8 {
                    for x in 0..16u8 {
                        let (a, b) = (name_of(&van, x, y, z), name_of(&ours, x, y, z));
                        if a == "coal_ore" {
                            vc += 1;
                            if b == "coal_ore" {
                                mc += 1;
                            } else {
                                *van_only_ours_block.entry(b).or_default() += 1;
                            }
                        } else if b == "coal_ore" {
                            oc += 1;
                            *ours_only_van_block.entry(a).or_default() += 1;
                        }
                    }
                }
            }
            eprintln!(
                "TASK_K (38,22) coal_ore vanilla {vc} ours {} same {mc}",
                oc + mc
            );
            eprintln!("TASK_K van_only -> ours blocks: {van_only_ours_block:?}");
            eprintln!("TASK_K ours_only -> van blocks: {ours_only_van_block:?}");
        }

        // --- I: Nether biome mismatches across -7..=7, -7..=7 (225 chunks) ---
        let mut n_chunks = 0usize;
        let mut n_cells = 0usize;
        let mut n_diffs = 0usize;
        let mut diff_pairs: HashMap<(String, String), usize> = HashMap::new();
        let n_targets = [
            "nether_quartz_ore",
            "nether_gold_ore",
            "ancient_debris",
            "glowstone",
            "basalt",
            "blackstone",
        ];
        let mut n_blocks: HashMap<&str, (usize, usize, usize)> = HashMap::new();
        for cz in -7i32..=7 {
            for cx in -7i32..=7 {
                let Some(region) = nether_regions.get(&(cx.div_euclid(32), cz.div_euclid(32)))
                else {
                    continue;
                };
                let Ok(Some(bytes)) = region.read_chunk(cx, cz) else {
                    continue;
                };
                let (_, tag) = ferrite_nbt::binary::read_named(&bytes).unwrap();
                let van = ferrite_world::chunk_from_nbt(&tag, 0, 256, registry.as_ref()).unwrap();
                let ours = g.generate(Dimension::Nether, cx, cz).unwrap().chunk;
                n_chunks += 1;
                if (-3..=3).contains(&cx) && (-3..=3).contains(&cz) {
                    for y in 0..128 {
                        for z in 0..16u8 {
                            for x in 0..16u8 {
                                let (a, b) = (name_of(&van, x, y, z), name_of(&ours, x, y, z));
                                for t in n_targets {
                                    let e = n_blocks.entry(t).or_default();
                                    e.0 += usize::from(a == t);
                                    e.1 += usize::from(b == t);
                                    e.2 += usize::from(a == t && b == t);
                                }
                            }
                        }
                    }
                }
                for (a, b) in van.sections().iter().zip(ours.sections().iter()) {
                    for i in 0..64 {
                        n_cells += 1;
                        let (va, vb) = (
                            a.biomes().get(i).unwrap_or(0),
                            b.biomes().get(i).unwrap_or(0),
                        );
                        if va != vb {
                            n_diffs += 1;
                            let na = ferrite_world::BlockStateRegistry::biome_name(
                                registry.as_ref(),
                                va,
                            )
                            .unwrap_or("?")
                            .to_owned();
                            let nb = ferrite_world::BlockStateRegistry::biome_name(
                                registry.as_ref(),
                                vb,
                            )
                            .unwrap_or("?")
                            .to_owned();
                            *diff_pairs.entry((na, nb)).or_default() += 1;
                        }
                    }
                }
            }
        }
        eprintln!(
            "TASK_I nether chunks {n_chunks} cells {n_cells} diffs {n_diffs} pairs {diff_pairs:?}"
        );
        for t in n_targets {
            let (v, o, m) = n_blocks.get(t).copied().unwrap_or_default();
            eprintln!("NETHER {t:18} vanilla {v:6} ours {o:6} same {m:6}");
        }
    }

    #[test]
    #[ignore = "needs an oracle world"]
    fn debug_end_blocks() {
        let end_files = std::env::var("FERRITE_END_REGIONS").unwrap();
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vanilla/26.3/generated");
        let registry = Arc::new(RuntimeRegistry::load(&base).unwrap());
        let g = RustGenerator::with_vanilla_data(777, Arc::clone(&registry), &base);
        let mut regions = HashMap::new();
        for file in end_files.split(',') {
            let name = Path::new(file)
                .file_name()
                .unwrap()
                .to_string_lossy()
                .into_owned();
            let parts: Vec<&str> = name.trim_end_matches(".mca").split('.').collect();
            let (rx, rz): (i32, i32) = (parts[1].parse().unwrap(), parts[2].parse().unwrap());
            regions.insert(
                (rx, rz),
                ferrite_world::RegionFile::open(Path::new(file), rx, rz).unwrap(),
            );
        }
        let name_of = |c: &ferrite_world::Chunk, x: u8, y: i32, z: u8| {
            c.block(x, y, z)
                .and_then(|s| ferrite_data::blocks::state(s as u16))
                .map(|(n, _)| n.strip_prefix("minecraft:").unwrap_or(n))
                .unwrap_or("air")
        };
        let targets = [
            "end_stone",
            "obsidian",
            "iron_bars",
            "bedrock",
            "chorus_plant",
            "chorus_flower",
        ];
        let mut totals: HashMap<&str, (usize, usize, usize)> = HashMap::new();
        let mut chunks = 0usize;
        let coords: Vec<(i32, i32)> = (-4..=4)
            .flat_map(|cz| (-4..=4).map(move |cx| (cx, cz)))
            .chain((-2..=2).flat_map(|cz| (62..=66).map(move |cx| (cx, cz))))
            .collect();
        for (cx, cz) in coords {
            let Some(region) = regions.get(&(cx.div_euclid(32), cz.div_euclid(32))) else {
                continue;
            };
            let Ok(Some(bytes)) = region.read_chunk(cx, cz) else {
                continue;
            };
            let (_, tag) = ferrite_nbt::binary::read_named(&bytes).unwrap();
            let van = ferrite_world::chunk_from_nbt(&tag, 0, 256, registry.as_ref()).unwrap();
            let ours = g.generate(Dimension::End, cx, cz).unwrap().chunk;
            chunks += 1;
            for y in 0..128 {
                for z in 0..16u8 {
                    for x in 0..16u8 {
                        let (a, b) = (name_of(&van, x, y, z), name_of(&ours, x, y, z));
                        for t in targets {
                            let e = totals.entry(t).or_default();
                            e.0 += usize::from(a == t);
                            e.1 += usize::from(b == t);
                            e.2 += usize::from(a == t && b == t);
                        }
                    }
                }
            }
        }
        eprintln!("END chunks {chunks}");
        for t in targets {
            let (v, o, m) = totals.get(t).copied().unwrap_or_default();
            eprintln!("END {t:14} vanilla {v:7} ours {o:7} same {m:7}");
        }
    }

    /// Compares the jigsaw structure blocks of the start at `STRUCTURE_CHUNK=cx,cz`
    /// (`STRUCTURE_ID`, default `village_snowy`) with an oracle world, block by block inside the
    /// pieces' boxes. Regions in `FERRITE_OVERWORLD_REGIONS`.
    #[test]
    #[ignore = "needs an oracle world"]
    fn debug_structure_blocks() {
        let files = std::env::var("FERRITE_OVERWORLD_REGIONS").unwrap();
        let at = std::env::var("STRUCTURE_CHUNK").unwrap();
        let id = std::env::var("STRUCTURE_ID").unwrap_or_else(|_| "village_snowy".into());
        let (sx, sz): (i32, i32) = {
            let mut it = at.split(',').map(|v| v.parse().unwrap());
            (it.next().unwrap(), it.next().unwrap())
        };
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vanilla/26.3/generated");
        let registry = Arc::new(RuntimeRegistry::load(&base).unwrap());
        let g = RustGenerator::with_vanilla_data(777, Arc::clone(&registry), &base);
        let start = g.jigsaw_start(Dimension::Overworld, &id, sx, sz).unwrap();
        let mut regions = HashMap::new();
        for file in files.split(',') {
            let name = Path::new(file)
                .file_name()
                .unwrap()
                .to_string_lossy()
                .into_owned();
            let parts: Vec<&str> = name.trim_end_matches(".mca").split('.').collect();
            let (rx, rz): (i32, i32) = (parts[1].parse().unwrap(), parts[2].parse().unwrap());
            regions.insert(
                (rx, rz),
                ferrite_world::RegionFile::open(Path::new(file), rx, rz).unwrap(),
            );
        }
        let name_of = |c: &ferrite_world::Chunk, x: u8, y: i32, z: u8| {
            c.block(x, y, z)
                .and_then(|s| ferrite_data::blocks::state(s as u16))
                .map_or_else(
                    || "?".to_owned(),
                    |(n, _)| n.trim_start_matches("minecraft:").to_owned(),
                )
        };
        let full = |c: &ferrite_world::Chunk, x: u8, y: i32, z: u8| {
            c.block(x, y, z)
                .and_then(|s| ferrite_data::blocks::state(s as u16))
                .map_or_else(
                    || "?".to_owned(),
                    |(n, props)| {
                        let mut out = n.trim_start_matches("minecraft:").to_owned();
                        if !props.is_empty() {
                            out.push('[');
                            for (i, (k, v)) in props.iter().enumerate() {
                                if i > 0 {
                                    out.push(',');
                                }
                                out.push_str(&format!("{k}={v}"));
                            }
                            out.push(']');
                        }
                        out
                    },
                )
        };
        let detail = std::env::var("STRUCTURE_DETAIL").is_ok();
        if let Ok(want) = std::env::var("STRUCTURE_GRID") {
            // `STRUCTURE_GRID=x0,x1,z0,z1,y0,y1`: both worlds' blocks of a box, one layer and z
            // per line: `a` cave_air, `.` air, `C` cobblestone, `M` mossy cobblestone, `$` chest,
            // `S` spawner, `B` tuff bricks, `t` tuff, `D` deepslate, `g` gravel, `#` other.
            let mut it = want.split(',').map(|v| v.parse::<i32>().unwrap());
            let (x0, x1, z0, z1, y0, y1) = (
                it.next().unwrap(),
                it.next().unwrap(),
                it.next().unwrap(),
                it.next().unwrap(),
                it.next().unwrap(),
                it.next().unwrap(),
            );
            let mut van: HashMap<(i32, i32), Option<ferrite_world::Chunk>> = HashMap::new();
            let mut ours: HashMap<(i32, i32), Option<ferrite_world::Chunk>> = HashMap::new();
            for cz in z0.div_euclid(16)..=z1.div_euclid(16) {
                for cx in x0.div_euclid(16)..=x1.div_euclid(16) {
                    let oracle = regions
                        .get(&(cx.div_euclid(32), cz.div_euclid(32)))
                        .and_then(|region| region.read_chunk(cx, cz).ok().flatten())
                        .and_then(|bytes| ferrite_nbt::binary::read_named(&bytes).ok())
                        .and_then(|(_, tag)| {
                            ferrite_world::chunk_from_nbt(&tag, -64, 384, registry.as_ref()).ok()
                        });
                    van.insert((cx, cz), oracle);
                    ours.insert(
                        (cx, cz),
                        g.generate(Dimension::Overworld, cx, cz)
                            .ok()
                            .map(|r| r.chunk),
                    );
                }
            }
            let sym = |name: &str| match name {
                "cave_air" => 'a',
                "air" => '.',
                "cobblestone" => 'C',
                "mossy_cobblestone" => 'M',
                "chest" => '$',
                "spawner" => 'S',
                "tuff_bricks" => 'B',
                "tuff" => 't',
                "deepslate" => 'D',
                "gravel" => 'g',
                _ => '#',
            };
            for gy in y0..=y1 {
                for gz in z0..=z1 {
                    let mut rows = [String::new(), String::new()];
                    for (side, row) in rows.iter_mut().enumerate() {
                        let chunks = if side == 0 { &van } else { &ours };
                        for gx in x0..=x1 {
                            let chunk = chunks
                                .get(&(gx.div_euclid(16), gz.div_euclid(16)))
                                .and_then(Option::as_ref);
                            row.push(chunk.map_or('?', |chunk| {
                                sym(&name_of(
                                    chunk,
                                    gx.rem_euclid(16) as u8,
                                    gy,
                                    gz.rem_euclid(16) as u8,
                                ))
                            }));
                        }
                    }
                    eprintln!("DBGSTRUCTGRID y {gy} z {gz} V {}", rows[0]);
                    eprintln!("DBGSTRUCTGRID y {gy} z {gz} O {}", rows[1]);
                }
            }
            return;
        }
        if let Ok(want) = std::env::var("STRUCTURE_COUNT") {
            // Total count of one block name over the 3x3 chunks around the start, both worlds:
            // tells a feature-stream shift (equal totals) from an over-placement.
            let want = want.trim_start_matches("minecraft:").to_owned();
            let (mut nv, mut no) = (0usize, 0usize);
            for cz in sz - 1..=sz + 1 {
                for cx in sx - 1..=sx + 1 {
                    let Some(region) = regions.get(&(cx.div_euclid(32), cz.div_euclid(32))) else {
                        continue;
                    };
                    let Ok(Some(bytes)) = region.read_chunk(cx, cz) else {
                        continue;
                    };
                    let (_, tag) = ferrite_nbt::binary::read_named(&bytes).unwrap();
                    let Ok(van) = ferrite_world::chunk_from_nbt(&tag, -64, 384, registry.as_ref())
                    else {
                        continue;
                    };
                    let ours = g.generate(Dimension::Overworld, cx, cz).unwrap().chunk;
                    for y in -64..320 {
                        for z in 0..16u8 {
                            for x in 0..16u8 {
                                if name_of(&van, x, y, z) == want {
                                    nv += 1;
                                }
                                if name_of(&ours, x, y, z) == want {
                                    no += 1;
                                }
                            }
                        }
                    }
                }
            }
            eprintln!("DBGSTRUCTCOUNT {want} vanilla {nv} ours {no}");
            return;
        }
        let mut vcache: HashMap<(i32, i32), Option<ferrite_world::Chunk>> = HashMap::new();
        let mut ocache: HashMap<(i32, i32), Option<ferrite_world::Chunk>> = HashMap::new();
        if std::env::var("STRUCTURE_PIECES").is_ok() {
            for (index, piece) in start.pieces.iter().enumerate() {
                let t = piece.templates.first().map_or("-", |t| t.location.as_str());
                eprintln!(
                    "DBGSTRUCTPIECE {index} {t} rot {} pos {:?} bounds {:?}",
                    piece.rotation, piece.position, piece.bounds
                );
            }
        }
        let (mut total, mut wrong, mut chunks) = (0usize, 0usize, 0usize);
        let mut kinds: HashMap<(String, String), usize> = HashMap::new();
        if let Ok(want) = std::env::var("STRUCTURE_AT") {
            let mut it = want.split(',').map(|v| v.parse::<i32>().unwrap());
            let at = [it.next().unwrap(), it.next().unwrap(), it.next().unwrap()];
            for (index, piece) in start.pieces.iter().enumerate() {
                let b = piece.bounds;
                if at[0] >= b[0]
                    && at[0] <= b[3]
                    && at[1] >= b[1]
                    && at[1] <= b[4]
                    && at[2] >= b[2]
                    && at[2] <= b[5]
                {
                    let t = piece.templates.first().map_or("-", |t| t.location.as_str());
                    eprintln!(
                        "DBGSTRUCTATPIECE {index} {t} rot {} pos {:?} bounds {:?}",
                        piece.rotation, piece.position, piece.bounds
                    );
                }
            }
        }
        for cz in sz - 10..=sz + 10 {
            for cx in sx - 10..=sx + 10 {
                let Some(region) = regions.get(&(cx.div_euclid(32), cz.div_euclid(32))) else {
                    continue;
                };
                let Ok(Some(bytes)) = region.read_chunk(cx, cz) else {
                    continue;
                };
                let (_, tag) = ferrite_nbt::binary::read_named(&bytes).unwrap();
                if !matches!(&tag, Tag::Compound(c)
                    if matches!(c.get("Status"), Some(Tag::String(s)) if s.ends_with("full")))
                {
                    continue;
                }
                chunks += 1;
                let van = ferrite_world::chunk_from_nbt(&tag, -64, 384, registry.as_ref()).unwrap();
                let ours = g.generate(Dimension::Overworld, cx, cz).unwrap().chunk;
                for z in 0..16u8 {
                    for x in 0..16u8 {
                        let (wx, wz) = (cx * 16 + i32::from(x), cz * 16 + i32::from(z));
                        for y in -60..200 {
                            let Some((piece_index, piece)) =
                                start.pieces.iter().enumerate().find(|(_, p)| {
                                    let b = p.bounds;
                                    wx >= b[0]
                                        && wx <= b[3]
                                        && y >= b[1]
                                        && y <= b[4]
                                        && wz >= b[2]
                                        && wz <= b[5]
                                })
                            else {
                                continue;
                            };
                            total += 1;
                            let (a, b) = (name_of(&van, x, y, z), name_of(&ours, x, y, z));
                            if a != b {
                                wrong += 1;
                                if let Ok(want) = std::env::var("STRUCTURE_CELLS")
                                    && (want == "*" || want == format!("{a}>{b}"))
                                {
                                    let t = piece
                                        .templates
                                        .first()
                                        .map_or("-", |t| t.location.as_str());
                                    eprintln!(
                                        "DBGSTRUCTCELL {wx},{y},{wz} piece {piece_index} {t} rot {} bounds {:?} {a}>{b}",
                                        piece.rotation, piece.bounds
                                    );
                                    if detail {
                                        let mut abs =
                                            |oracle: bool, wx: i32, wy: i32, wz: i32| -> String {
                                                let (ccx, ccz) =
                                                    (wx.div_euclid(16), wz.div_euclid(16));
                                                let (lx, lz) = (
                                                    wx.rem_euclid(16) as u8,
                                                    wz.rem_euclid(16) as u8,
                                                );
                                                let chunk = if oracle {
                                                    vcache
                                                        .entry((ccx, ccz))
                                                        .or_insert_with(|| {
                                                            let region = regions.get(&(
                                                                ccx.div_euclid(32),
                                                                ccz.div_euclid(32),
                                                            ))?;
                                                            let bytes = region
                                                                .read_chunk(ccx, ccz)
                                                                .ok()??;
                                                            let (_, tag) =
                                                                ferrite_nbt::binary::read_named(
                                                                    &bytes,
                                                                )
                                                                .ok()?;
                                                            ferrite_world::chunk_from_nbt(
                                                                &tag,
                                                                -64,
                                                                384,
                                                                registry.as_ref(),
                                                            )
                                                            .ok()
                                                        })
                                                        .as_ref()
                                                } else {
                                                    ocache
                                                        .entry((ccx, ccz))
                                                        .or_insert_with(|| {
                                                            g.generate(
                                                                Dimension::Overworld,
                                                                ccx,
                                                                ccz,
                                                            )
                                                            .ok()
                                                            .map(|r| r.chunk)
                                                        })
                                                        .as_ref()
                                                };
                                                chunk.map_or_else(
                                                    || "?".to_owned(),
                                                    |c| full(c, lx, wy, lz),
                                                )
                                            };
                                        eprintln!(
                                            "DBGSTRUCTAT {wx},{y},{wz} V {} | O {}",
                                            abs(true, wx, y, wz),
                                            abs(false, wx, y, wz)
                                        );
                                        for (dx, dy, dz) in [
                                            (0, 1, 0),
                                            (0, -1, 0),
                                            (1, 0, 0),
                                            (-1, 0, 0),
                                            (0, 0, 1),
                                            (0, 0, -1),
                                        ] {
                                            let (va, ob) = (
                                                abs(true, wx + dx, y + dy, wz + dz),
                                                abs(false, wx + dx, y + dy, wz + dz),
                                            );
                                            if va != ob {
                                                eprintln!(
                                                    "DBGSTRUCTNB {dx},{dy},{dz} V {va} | O {ob}"
                                                );
                                            }
                                        }
                                    }
                                }
                                *kinds.entry((a, b)).or_default() += 1;
                            }
                        }
                    }
                }
            }
        }
        let mut top: Vec<_> = kinds.into_iter().collect();
        top.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
        eprintln!("DBGSTRUCT chunks {chunks} total {total} wrong {wrong}");
        for ((a, b), n) in top.iter().take(25) {
            eprintln!("DBGSTRUCT  vanilla {a} ours {b}: {n}");
        }
    }

    /// Underground water (`y < 40`) of every full chunk in the oracle regions, vanilla against
    /// ours: the aquifer's flooded caves. Regions in `FERRITE_OVERWORLD_REGIONS`.
    #[test]
    #[ignore = "needs an oracle world"]
    fn debug_aquifer_water() {
        let files = std::env::var("FERRITE_OVERWORLD_REGIONS").unwrap();
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vanilla/26.3/generated");
        let registry = Arc::new(RuntimeRegistry::load(&base).unwrap());
        let g = RustGenerator::with_vanilla_data(777, Arc::clone(&registry), &base);
        let water = ferrite_data::blocks::default_state("minecraft:water").unwrap();
        let (mut chunks, mut both, mut only_vanilla, mut only_ours) = (0, 0usize, 0usize, 0usize);
        let mut worst: Vec<(usize, i32, i32)> = Vec::new();
        for file in files.split(',') {
            let name = Path::new(file)
                .file_name()
                .unwrap()
                .to_string_lossy()
                .into_owned();
            let parts: Vec<&str> = name.trim_end_matches(".mca").split('.').collect();
            let (rx, rz): (i32, i32) = (parts[1].parse().unwrap(), parts[2].parse().unwrap());
            let region = ferrite_world::RegionFile::open(Path::new(file), rx, rz).unwrap();
            for lz in 0..32 {
                for lx in 0..32 {
                    let (cx, cz) = (rx * 32 + lx, rz * 32 + lz);
                    let Ok(Some(bytes)) = region.read_chunk(cx, cz) else {
                        continue;
                    };
                    let (_, tag) = ferrite_nbt::binary::read_named(&bytes).unwrap();
                    if !matches!(&tag, Tag::Compound(c)
                        if matches!(c.get("Status"), Some(Tag::String(s)) if s.ends_with("full")))
                    {
                        continue;
                    }
                    let van =
                        ferrite_world::chunk_from_nbt(&tag, -64, 384, registry.as_ref()).unwrap();
                    let ours = g.generate(Dimension::Overworld, cx, cz).unwrap().chunk;
                    chunks += 1;
                    let (mut ov, mut oo) = (0usize, 0usize);
                    for z in 0..16u8 {
                        for x in 0..16u8 {
                            for y in -60..40 {
                                let a = van.block(x, y, z) == Some(u32::from(water) as _);
                                let b = ours.block(x, y, z) == Some(u32::from(water) as _);
                                match (a, b) {
                                    (true, true) => both += 1,
                                    (true, false) => {
                                        only_vanilla += 1;
                                        ov += 1;
                                    }
                                    (false, true) => {
                                        only_ours += 1;
                                        oo += 1;
                                    }
                                    _ => {}
                                }
                            }
                        }
                    }
                    if ov + oo > 0 {
                        worst.push((ov + oo, cx, cz));
                    }
                }
            }
        }
        worst.sort_by_key(|w| std::cmp::Reverse(w.0));
        eprintln!(
            "DBGAQW chunks {chunks} both {both} only_vanilla {only_vanilla} only_ours {only_ours}"
        );
        for (n, cx, cz) in worst.iter().take(10) {
            eprintln!("DBGAQW  chunk {cx},{cz}: {n} differing");
        }
    }

    /// Air against solid underground, by height band, over every full chunk of the oracle
    /// regions (`CAVE_STRIDE=n` takes every n-th chunk): where the caves differ.
    #[test]
    #[ignore = "needs an oracle world"]
    fn debug_cave_shape() {
        let files = std::env::var("FERRITE_OVERWORLD_REGIONS").unwrap();
        let stride: i32 = std::env::var("CAVE_STRIDE")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(1);
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vanilla/26.3/generated");
        let registry = Arc::new(RuntimeRegistry::load(&base).unwrap());
        let g = RustGenerator::with_vanilla_data(777, Arc::clone(&registry), &base);
        let is_air = |c: &ferrite_world::Chunk, x: u8, y: i32, z: u8| {
            c.block(x, y, z)
                .is_some_and(|s| ferrite_data::block_props::get(s as u16).is_air)
        };
        // band -> (both air, only vanilla air, only ours air)
        let mut bands = [[0usize; 3]; 12];
        let mut chunks = 0;
        for file in files.split(',') {
            let name = Path::new(file)
                .file_name()
                .unwrap()
                .to_string_lossy()
                .into_owned();
            let parts: Vec<&str> = name.trim_end_matches(".mca").split('.').collect();
            let (rx, rz): (i32, i32) = (parts[1].parse().unwrap(), parts[2].parse().unwrap());
            let region = ferrite_world::RegionFile::open(Path::new(file), rx, rz).unwrap();
            for lz in 0..32 {
                for lx in 0..32 {
                    let (cx, cz) = (rx * 32 + lx, rz * 32 + lz);
                    if (cx + cz * 31).rem_euclid(stride) != 0 {
                        continue;
                    }
                    let Ok(Some(bytes)) = region.read_chunk(cx, cz) else {
                        continue;
                    };
                    let (_, tag) = ferrite_nbt::binary::read_named(&bytes).unwrap();
                    if !matches!(&tag, Tag::Compound(c)
                        if matches!(c.get("Status"), Some(Tag::String(s)) if s.ends_with("full")))
                    {
                        continue;
                    }
                    let van =
                        ferrite_world::chunk_from_nbt(&tag, -64, 384, registry.as_ref()).unwrap();
                    let ours = g.generate(Dimension::Overworld, cx, cz).unwrap().chunk;
                    chunks += 1;
                    for z in 0..16u8 {
                        for x in 0..16u8 {
                            for y in -64..32 {
                                let band = ((y + 64) / 8) as usize;
                                match (is_air(&van, x, y, z), is_air(&ours, x, y, z)) {
                                    (true, true) => bands[band][0] += 1,
                                    (true, false) => bands[band][1] += 1,
                                    (false, true) => bands[band][2] += 1,
                                    _ => {}
                                }
                            }
                        }
                    }
                }
            }
        }
        eprintln!("DBGCAVE chunks {chunks}");
        for (i, b) in bands.iter().enumerate() {
            let lo = i as i32 * 8 - 64;
            eprintln!(
                "DBGCAVE y {lo}..{}: both {} only_vanilla {} only_ours {}",
                lo + 7,
                b[0],
                b[1],
                b[2]
            );
        }
    }

    /// Dumps the three worst layers of `CAVE_CHUNK=cx,cz` as maps: `.` air in both, `#` solid in
    /// both, `V` air only in vanilla, `O` air only in ours.
    #[test]
    #[ignore = "needs an oracle world"]
    fn debug_cave_slice() {
        let files = std::env::var("FERRITE_OVERWORLD_REGIONS").unwrap();
        let at = std::env::var("CAVE_CHUNK").unwrap();
        let (cx, cz): (i32, i32) = {
            let mut it = at.split(',').map(|v| v.parse().unwrap());
            (it.next().unwrap(), it.next().unwrap())
        };
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vanilla/26.3/generated");
        let registry = Arc::new(RuntimeRegistry::load(&base).unwrap());
        let g = RustGenerator::with_vanilla_data(777, Arc::clone(&registry), &base);
        let mut found = None;
        for file in files.split(',') {
            let name = Path::new(file)
                .file_name()
                .unwrap()
                .to_string_lossy()
                .into_owned();
            let parts: Vec<&str> = name.trim_end_matches(".mca").split('.').collect();
            let (rx, rz): (i32, i32) = (parts[1].parse().unwrap(), parts[2].parse().unwrap());
            if (rx, rz) == (cx.div_euclid(32), cz.div_euclid(32)) {
                let region = ferrite_world::RegionFile::open(Path::new(file), rx, rz).unwrap();
                found = region.read_chunk(cx, cz).unwrap();
            }
        }
        let (_, tag) = ferrite_nbt::binary::read_named(&found.unwrap()).unwrap();
        let van = ferrite_world::chunk_from_nbt(&tag, -64, 384, registry.as_ref()).unwrap();
        let ours = g.generate(Dimension::Overworld, cx, cz).unwrap().chunk;
        let air = |c: &ferrite_world::Chunk, x: u8, y: i32, z: u8| {
            c.block(x, y, z)
                .is_some_and(|s| ferrite_data::block_props::get(s as u16).is_air)
        };
        let mut layers: Vec<(usize, i32)> = (-60..40)
            .map(|y| {
                let mut n = 0;
                for z in 0..16u8 {
                    for x in 0..16u8 {
                        if air(&van, x, y, z) != air(&ours, x, y, z) {
                            n += 1;
                        }
                    }
                }
                (n, y)
            })
            .collect();
        layers.sort_by_key(|l| std::cmp::Reverse(l.0));
        if let Ok(probe) = std::env::var("CAVE_PROBE") {
            let v: Vec<i32> = probe.split(',').map(|v| v.parse().unwrap()).collect();
            let name = |c: &ferrite_world::Chunk| {
                c.block(v[0] as u8, v[1], v[2] as u8)
                    .and_then(|s| ferrite_data::blocks::state(s as u16))
                    .map_or_else(|| "?".to_owned(), |(n, _)| n.to_owned())
            };
            eprintln!("DBGPROBE vanilla {} ours {}", name(&van), name(&ours));
            let quart = |c: &ferrite_world::Chunk| {
                let section = ((v[1] + 64) >> 4) as usize;
                let index = (((v[1] + 64) & 15) >> 2) as usize * 16
                    + (v[2] as usize >> 2) * 4
                    + (v[0] as usize >> 2);
                c.sections()[section].biomes().get(index).unwrap_or(0)
            };
            eprintln!(
                "DBGPROBE biome vanilla {} ours {}",
                registry.biome_name(quart(&van)).unwrap_or("?"),
                registry.biome_name(quart(&ours)).unwrap_or("?")
            );
        }
        for (n, y) in layers.iter().take(3) {
            eprintln!("DBGSLICE y {y} differing {n}");
            for z in 0..16u8 {
                let row: String = (0..16u8)
                    .map(|x| match (air(&van, x, *y, z), air(&ours, x, *y, z)) {
                        (true, true) => '.',
                        (false, false) => '#',
                        (true, false) => 'V',
                        (false, true) => 'O',
                    })
                    .collect();
                eprintln!("DBGSLICE {row}");
            }
        }
    }

    /// Compares the stronghold blocks at `STRONGHOLD_CHUNK=cx,cz` with an oracle world, block by
    /// block inside the piece boxes. Regions in `FERRITE_OVERWORLD_REGIONS`.
    #[test]
    #[ignore = "needs an oracle world"]
    fn debug_stronghold_blocks() {
        let files = std::env::var("FERRITE_OVERWORLD_REGIONS").unwrap();
        let at = std::env::var("STRONGHOLD_CHUNK").unwrap();
        let (sx, sz): (i32, i32) = {
            let mut it = at.split(',').map(|v| v.parse().unwrap());
            (it.next().unwrap(), it.next().unwrap())
        };
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vanilla/26.3/generated");
        let registry = Arc::new(RuntimeRegistry::load(&base).unwrap());
        let g = RustGenerator::with_vanilla_data(777, Arc::clone(&registry), &base);
        let boxes: Vec<[i32; 6]> = stronghold::layout(777, sx, sz, 63, -64)
            .iter()
            .filter(|p| p.kind != stronghold::Kind::Filler)
            .map(|p| p.bounds)
            .take(
                std::env::var("STRONGHOLD_PIECES")
                    .ok()
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(usize::MAX),
            )
            .collect();
        if let Ok(cell) = std::env::var("STRONGHOLD_AT") {
            let c: Vec<i32> = cell.split(',').map(|v| v.parse().unwrap()).collect();
            for (index, p) in stronghold::layout(777, sx, sz, 63, -64).iter().enumerate() {
                let b = p.bounds;
                if c[0] >= b[0] - 1
                    && c[0] <= b[3] + 1
                    && c[1] >= b[1] - 1
                    && c[1] <= b[4] + 1
                    && c[2] >= b[2] - 1
                    && c[2] <= b[5] + 1
                {
                    eprintln!("DBGAT piece {index} {:?} {b:?}", p.kind);
                }
            }
        }
        if let Ok(cell) = std::env::var("STRONGHOLD_TERRAIN") {
            // `x0,y,z0,x1,z1`: our terrain-only blocks of one layer (a = air-like, s = solid).
            let c: Vec<i32> = cell.split(',').map(|v| v.parse().unwrap()).collect();
            for z in c[2]..=c[4] {
                let mut row = String::new();
                for x in c[0]..=c[3] {
                    let t = g.terrain_of(x.div_euclid(16), z.div_euclid(16));
                    let col = ((z & 15) * 16 + (x & 15)) as usize;
                    let st = t.blocks[(c[1] - t.min_y) as usize * 256 + col];
                    let name = ferrite_data::blocks::state(st).map_or("?", |(n, _)| n);
                    row.push(match name {
                        "minecraft:air" | "minecraft:cave_air" => '.',
                        "minecraft:water" => 'w',
                        "minecraft:lava" => 'l',
                        _ => 's',
                    });
                }
                eprintln!("DBGTERR {z} {row}");
            }
        }
        let mut regions = HashMap::new();
        for file in files.split(',') {
            let name = Path::new(file)
                .file_name()
                .unwrap()
                .to_string_lossy()
                .into_owned();
            let parts: Vec<&str> = name.trim_end_matches(".mca").split('.').collect();
            let (rx, rz): (i32, i32) = (parts[1].parse().unwrap(), parts[2].parse().unwrap());
            regions.insert(
                (rx, rz),
                ferrite_world::RegionFile::open(Path::new(file), rx, rz).unwrap(),
            );
        }
        let name_of = |c: &ferrite_world::Chunk, x: u8, y: i32, z: u8| {
            c.block(x, y, z)
                .and_then(|s| ferrite_data::blocks::state(s as u16))
                .map_or_else(
                    || "?".to_owned(),
                    |(n, _)| n.trim_start_matches("minecraft:").to_owned(),
                )
        };
        let (mut total, mut wrong, mut chunks) = (0usize, 0usize, 0usize);
        let mut kinds: HashMap<(String, String), usize> = HashMap::new();
        let mut per_chunk: HashMap<(i32, i32), (usize, usize)> = HashMap::new();
        let mut per_box: HashMap<(i32, i32, usize), usize> = HashMap::new();
        for cz in sz - 9..=sz + 9 {
            for cx in sx - 9..=sx + 9 {
                let Some(region) = regions.get(&(cx.div_euclid(32), cz.div_euclid(32))) else {
                    continue;
                };
                let Ok(Some(bytes)) = region.read_chunk(cx, cz) else {
                    continue;
                };
                let (_, tag) = ferrite_nbt::binary::read_named(&bytes).unwrap();
                if !matches!(&tag, Tag::Compound(c)
                    if matches!(c.get("Status"), Some(Tag::String(s)) if s.ends_with("full")))
                {
                    continue;
                }
                chunks += 1;
                let van = ferrite_world::chunk_from_nbt(&tag, -64, 384, registry.as_ref()).unwrap();
                let ours = g.generate(Dimension::Overworld, cx, cz).unwrap().chunk;
                if let Ok(list) = std::env::var("STRONGHOLD_NEIGH") {
                    // `x,y,z;x,y,z`: both worlds' blocks at each cell and its six neighbours
                    // that lie inside this chunk (`V` oracle, `O` ours).
                    for cell in list.split(';') {
                        let c: Vec<i32> = cell.split(',').map(|v| v.parse().unwrap()).collect();
                        if c[0].div_euclid(16) != cx || c[2].div_euclid(16) != cz {
                            continue;
                        }
                        for (dx, dy, dz) in [
                            (0, 0, 0),
                            (1, 0, 0),
                            (-1, 0, 0),
                            (0, 1, 0),
                            (0, -1, 0),
                            (0, 0, 1),
                            (0, 0, -1),
                        ] {
                            let (x, z) = (c[0] + dx, c[2] + dz);
                            if x.div_euclid(16) != cx || z.div_euclid(16) != cz {
                                continue;
                            }
                            let (lx, lz) = (x.rem_euclid(16) as u8, z.rem_euclid(16) as u8);
                            eprintln!(
                                "DBGNEIGH {cell} d({dx},{dy},{dz}) V {} O {}",
                                name_of(&van, lx, c[1] + dy, lz),
                                name_of(&ours, lx, c[1] + dy, lz)
                            );
                        }
                    }
                }
                if (cx, cz) == (sx, sz) && std::env::var("STRONGHOLD_DUMP").is_ok() {
                    let b = boxes[std::env::var("STRONGHOLD_BOX")
                        .ok()
                        .and_then(|v| v.parse().ok())
                        .unwrap_or(0)];
                    let letter = |n: &str| match n {
                        "stone_bricks" => 'b',
                        "mossy_stone_bricks" => 'm',
                        "cracked_stone_bricks" => 'c',
                        "infested_stone_bricks" => 'i',
                        "cave_air" => '.',
                        "air" => ' ',
                        "stone" => 's',
                        "smooth_stone_slab" => '_',
                        _ => '?',
                    };
                    for y in b[1]..=b[4] {
                        for (label, chunk) in [("vanilla", &van), ("ours   ", &ours)] {
                            let mut rows = String::new();
                            for z in b[2]..=b[5] {
                                for x in b[0]..=b[3] {
                                    rows.push(letter(&name_of(
                                        chunk,
                                        (x - cx * 16) as u8,
                                        y,
                                        (z - cz * 16) as u8,
                                    )));
                                }
                                rows.push('/');
                            }
                            eprintln!("DBGDUMP y{y} {label} {rows}");
                        }
                    }
                }
                for z in 0..16u8 {
                    for x in 0..16u8 {
                        let (wx, wz) = (cx * 16 + i32::from(x), cz * 16 + i32::from(z));
                        for y in -60..60 {
                            if !boxes.iter().any(|b| {
                                wx >= b[0]
                                    && wx <= b[3]
                                    && y >= b[1]
                                    && y <= b[4]
                                    && wz >= b[2]
                                    && wz <= b[5]
                            }) {
                                continue;
                            }
                            total += 1;
                            let (a, b) = (name_of(&van, x, y, z), name_of(&ours, x, y, z));
                            per_chunk.entry((cx, cz)).or_default().1 += 1;
                            if a != b {
                                if let Some(first) = boxes.iter().position(|b| {
                                    wx >= b[0]
                                        && wx <= b[3]
                                        && y >= b[1]
                                        && y <= b[4]
                                        && wz >= b[2]
                                        && wz <= b[5]
                                }) {
                                    *per_box.entry((cx, cz, first)).or_default() += 1;
                                }
                                if std::env::var_os("STRONGHOLD_CELLS").is_some()
                                    && !(a.ends_with("bricks") && b.ends_with("bricks"))
                                {
                                    eprintln!("DBGCELL {wx},{y},{wz} vanilla {a} ours {b}");
                                }
                                per_chunk.entry((cx, cz)).or_default().0 += 1;
                                wrong += 1;
                                *kinds.entry((a, b)).or_default() += 1;
                            }
                        }
                    }
                }
            }
        }
        let mut top: Vec<_> = kinds.into_iter().collect();
        top.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
        eprintln!("DBGSB chunks {chunks} total {total} wrong {wrong}");
        let mut boxed: Vec<_> = per_box.into_iter().collect();
        boxed.sort();
        for ((cx, cz, index), n) in boxed {
            if (cx, cz) == (-29, -105) || (cx, cz) == (-30, -105) {
                eprintln!(
                    "DBGBOX chunk {cx},{cz} box {index} {:?} wrong {n}",
                    boxes[index]
                );
            }
        }
        let mut worst: Vec<_> = per_chunk.into_iter().collect();
        worst.sort_by_key(|(at, (w, _))| (std::cmp::Reverse(*w), *at));
        for ((cx, cz), (w, t)) in worst.iter().take(40) {
            eprintln!("DBGSB chunk {cx},{cz} wrong {w} of {t}");
        }
        for ((a, b), n) in top.iter().take(20) {
            eprintln!("DBGSB  vanilla {a} ours {b}: {n}");
        }
    }

    #[test]
    #[ignore = "prints coordinates"]
    fn debug_stronghold_cells() {
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vanilla/26.3/generated");
        let registry = Arc::new(RuntimeRegistry::load(&base).unwrap());
        let g = RustGenerator::with_vanilla_data(777, Arc::clone(&registry), &base);
        let mut cells: Vec<_> = g.stronghold_cells().values().copied().collect();
        cells.sort_by_key(|(x, z)| x * x + z * z);
        for (x, z) in cells.iter().take(4) {
            eprintln!("DBGSTRONG chunk ({x},{z}) block ({},{})", x * 16, z * 16);
        }
    }

    #[test]
    #[ignore = "prints coordinates"]
    fn debug_locate_biome() {
        let target = std::env::var("BIOME").unwrap_or_else(|_| "minecraft:frozen_ocean".into());
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vanilla/26.3/generated");
        let registry = Arc::new(RuntimeRegistry::load(&base).unwrap());
        let g = RustGenerator::with_vanilla_data(777, Arc::clone(&registry), &base);
        for (x, z) in [
            (0, 0),
            (4000, 0),
            (-4000, 0),
            (0, 4000),
            (0, -4000),
            (6000, 6000),
            (-6000, -6000),
        ] {
            let found = g
                .locate_biome(Dimension::Overworld, &target, x, z, 6000)
                .unwrap();
            eprintln!("DBGLOC from ({x},{z}): {found:?}");
        }
    }

    /// Diagnostic: positions of vein-only raw ore blocks in oracle chunks versus ours.
    #[test]
    #[ignore = "needs FERRITE_OVERWORLD_REGIONS from a vanilla server run"]
    fn debug_overworld_veins() {
        let files = std::env::var("FERRITE_OVERWORLD_REGIONS").unwrap();
        let limit: usize = std::env::var("LIMIT")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(40);
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vanilla/26.3/generated");
        let registry = Arc::new(RuntimeRegistry::load(&base).unwrap());
        let g = RustGenerator::with_vanilla_data(777, Arc::clone(&registry), &base);
        // `VEIN_BLOCKS` (comma separated) and `VEIN_TOP` retarget the comparison, e.g. to icebergs.
        let wanted: Vec<String> = std::env::var("VEIN_BLOCKS")
            .unwrap_or_else(|_| "minecraft:raw_iron_block,minecraft:raw_copper_block".into())
            .split(',')
            .map(str::to_owned)
            .collect();
        let top: i32 = std::env::var("VEIN_TOP")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(64);
        let raw = |c: &ferrite_world::Chunk, x: u8, y: i32, z: u8| {
            c.block(x, y, z)
                .and_then(|s| ferrite_data::blocks::state(s as u16))
                .is_some_and(|(n, _)| wanted.iter().any(|w| w == n))
        };
        let (mut van_raw, mut our_raw, mut both, mut done) = (0usize, 0usize, 0usize, 0usize);
        'outer: for file in files.split(',') {
            let name = Path::new(file)
                .file_name()
                .unwrap()
                .to_string_lossy()
                .into_owned();
            let parts: Vec<&str> = name.trim_end_matches(".mca").split('.').collect();
            let (rx, rz): (i32, i32) = (parts[1].parse().unwrap(), parts[2].parse().unwrap());
            let region = ferrite_world::RegionFile::open(Path::new(file), rx, rz).unwrap();
            for lz in 0..32 {
                for lx in 0..32 {
                    let (cx, cz) = (rx * 32 + lx, rz * 32 + lz);
                    let Ok(Some(bytes)) = region.read_chunk(cx, cz) else {
                        continue;
                    };
                    let (_, tag) = ferrite_nbt::binary::read_named(&bytes).unwrap();
                    let full = matches!(&tag, Tag::Compound(c)
                        if matches!(c.get("Status"), Some(Tag::String(s)) if s.ends_with("full")));
                    if !full {
                        continue;
                    }
                    if done >= limit {
                        break 'outer;
                    }
                    done += 1;
                    let van =
                        ferrite_world::chunk_from_nbt(&tag, -64, 384, registry.as_ref()).unwrap();
                    let ours = g.generate(Dimension::Overworld, cx, cz).unwrap().chunk;
                    for z in 0..16u8 {
                        for x in 0..16u8 {
                            for y in -64..top {
                                let (a, b) = (raw(&van, x, y, z), raw(&ours, x, y, z));
                                van_raw += usize::from(a);
                                our_raw += usize::from(b);
                                both += usize::from(a && b);
                            }
                        }
                    }
                }
            }
        }
        eprintln!("DBGVEIN chunks {done} vanilla_raw {van_raw} ours_raw {our_raw} both {both}");
    }

    /// Diagnostic: how the natural top layers of oracle overworld chunks compare with ours.
    /// `FERRITE_OVERWORLD_REGIONS` lists `r.X.Z.mca` files (comma separated); `STRIDE` samples
    /// every n-th generated chunk and `LIMIT` caps the total.
    #[test]
    #[ignore]
    fn debug_overworld_surface() {
        let files = std::env::var("FERRITE_OVERWORLD_REGIONS").unwrap();
        let limit: usize = std::env::var("LIMIT")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(40);
        let stride: usize = std::env::var("STRIDE")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(1);
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vanilla/26.3/generated");
        let registry = Arc::new(RuntimeRegistry::load(&base).unwrap());
        let g = RustGenerator::with_vanilla_data(777, Arc::clone(&registry), &base);
        let natural = |n: &str| {
            n.ends_with("terracotta")
                || matches!(
                    n,
                    "minecraft:stone"
                        | "minecraft:deepslate"
                        | "minecraft:dirt"
                        | "minecraft:grass_block"
                        | "minecraft:coarse_dirt"
                        | "minecraft:podzol"
                        | "minecraft:mycelium"
                        | "minecraft:sand"
                        | "minecraft:red_sand"
                        | "minecraft:sandstone"
                        | "minecraft:red_sandstone"
                        | "minecraft:gravel"
                        | "minecraft:mud"
                        | "minecraft:snow_block"
                        | "minecraft:packed_ice"
                        | "minecraft:ice"
                        | "minecraft:powder_snow"
                        | "minecraft:calcite"
                )
        };
        let mut total = 0usize;
        let mut equal = 0usize;
        let mut kinds: std::collections::BTreeMap<String, usize> = Default::default();
        let mut done = 0usize;
        let mut seen = 0usize;
        let mut samples = 0usize;
        'outer: for file in files.split(',') {
            let name = Path::new(file)
                .file_name()
                .unwrap()
                .to_string_lossy()
                .into_owned();
            let parts: Vec<&str> = name.trim_end_matches(".mca").split('.').collect();
            let (rx, rz): (i32, i32) = (parts[1].parse().unwrap(), parts[2].parse().unwrap());
            let region = ferrite_world::RegionFile::open(Path::new(file), rx, rz).unwrap();
            for lz in 0..32 {
                for lx in 0..32 {
                    let (cx, cz) = (rx * 32 + lx, rz * 32 + lz);
                    let Ok(Some(bytes)) = region.read_chunk(cx, cz) else {
                        continue;
                    };
                    let (_, tag) = ferrite_nbt::binary::read_named(&bytes).unwrap();
                    let full = matches!(&tag, Tag::Compound(c)
                        if matches!(c.get("Status"), Some(Tag::String(s)) if s.ends_with("full")));
                    if !full {
                        continue;
                    }
                    seen += 1;
                    if !seen.is_multiple_of(stride) {
                        continue;
                    }
                    if done >= limit {
                        break 'outer;
                    }
                    done += 1;
                    let van =
                        ferrite_world::chunk_from_nbt(&tag, -64, 384, registry.as_ref()).unwrap();
                    let ours = g.generate(Dimension::Overworld, cx, cz).unwrap().chunk;
                    for z in 0..16u8 {
                        for x in 0..16u8 {
                            let layers = |c: &ferrite_world::Chunk| -> Vec<String> {
                                let mut out = Vec::new();
                                for y in (-64..320).rev() {
                                    let Some(n) = c
                                        .block(x, y, z)
                                        .and_then(|s| ferrite_data::blocks::state(s as u16))
                                        .map(|(n, _)| n)
                                    else {
                                        continue;
                                    };
                                    if natural(n) {
                                        out.push(n.to_owned());
                                        if out.len() == 6 {
                                            break;
                                        }
                                    }
                                }
                                out
                            };
                            let (a, b) = (layers(&van), layers(&ours));
                            let min_top: i32 = std::env::var("MINTOP")
                                .ok()
                                .and_then(|v| v.parse().ok())
                                .unwrap_or(-64);
                            let top_y = (-64..320)
                                .rev()
                                .find(|&y| {
                                    van.block(x, y, z).is_some_and(|s| {
                                        ferrite_data::blocks::state(s as u16)
                                            .is_some_and(|(n, _)| natural(n))
                                    })
                                })
                                .unwrap_or(-64);
                            if top_y < min_top {
                                continue;
                            }
                            total += 1;
                            if a == b {
                                equal += 1;
                            } else if let Some(i) =
                                (0..a.len().min(b.len())).find(|&i| a[i] != b[i])
                            {
                                if i == 0
                                    && samples < 24
                                    && a[0] == std::env::var("WANT").unwrap_or_default()
                                {
                                    samples += 1;
                                    let top = (-64..320)
                                        .rev()
                                        .find(|&y| {
                                            van.block(x, y, z).is_some_and(|s| {
                                                ferrite_data::blocks::state(s as u16)
                                                    .is_some_and(|(n, _)| natural(n))
                                            })
                                        })
                                        .unwrap_or(0);
                                    let sec = ((top + 64) / 16) as usize;
                                    let q = (((top + 64) % 16) / 4) as usize * 16
                                        + (z as usize / 4) * 4
                                        + x as usize / 4;
                                    let biome = van
                                        .sections()
                                        .get(sec)
                                        .and_then(|s| s.biomes().get(q))
                                        .and_then(|id| {
                                            ferrite_world::BlockStateRegistry::biome_name(
                                                registry.as_ref(),
                                                id,
                                            )
                                        })
                                        .unwrap_or("?");
                                    eprintln!(
                                        "DBGSURF sample ({},{}) y{top} biome {biome} van {:?} ours {:?}",
                                        cx * 16 + i32::from(x),
                                        cz * 16 + i32::from(z),
                                        &a[..3.min(a.len())],
                                        &b[..3.min(b.len())]
                                    );
                                }
                                *kinds
                                    .entry(format!("layer{i}: {} -> {}", a[i], b[i]))
                                    .or_default() += 1;
                            } else {
                                *kinds
                                    .entry(format!("length {} vs {}", a.len(), b.len()))
                                    .or_default() += 1;
                            }
                        }
                    }
                }
            }
        }
        eprintln!("DBGSURF {equal}/{total} columns identical in {done} chunks");
        let mut list: Vec<_> = kinds.into_iter().collect();
        list.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
        for (k, n) in list.iter().take(30) {
            eprintln!("DBGSURF {n} x {k}");
        }
    }

    /// Diagnostic: per-block-name count differences between a real nether chunk and ours.
    #[test]
    #[ignore]
    fn debug_nether_histogram() {
        let region = std::env::var("FERRITE_NETHER_REGION").unwrap();
        let (cx, cz): (i32, i32) = (
            std::env::var("CX").unwrap().parse().unwrap(),
            std::env::var("CZ").unwrap().parse().unwrap(),
        );
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vanilla/26.3/generated");
        let registry = Arc::new(RuntimeRegistry::load(&base).unwrap());
        let g = RustGenerator::with_vanilla_data(777, Arc::clone(&registry), &base);
        eprintln!(
            "DBG nether material loaded: {}",
            g.nether_gen().settings.material.is_some()
        );
        let region = ferrite_world::RegionFile::open(Path::new(&region), 0, 0).unwrap();
        let bytes = region.read_chunk(cx, cz).unwrap().unwrap();
        let (_, tag) = ferrite_nbt::binary::read_named(&bytes).unwrap();
        let van = ferrite_world::chunk_from_nbt(&tag, 0, 256, registry.as_ref()).unwrap();
        let ours = g.generate(Dimension::Nether, cx, cz).unwrap().chunk;
        let mut biome_diff = 0;
        let mut samples = Vec::new();
        for (sy, (a, b)) in van
            .sections()
            .iter()
            .zip(ours.sections().iter())
            .enumerate()
        {
            for i in 0..64 {
                let (va, vb) = (a.biomes().get(i), b.biomes().get(i));
                if va != vb {
                    biome_diff += 1;
                    if samples.len() < 6 {
                        samples.push((sy, i, va, vb));
                    }
                }
            }
        }
        eprintln!("DBG stored biome cells differing: {biome_diff} samples {samples:?}");
        let mut names: std::collections::BTreeMap<String, usize> = Default::default();
        for sec in van.sections() {
            for i in 0..64 {
                let id = sec.biomes().get(i).unwrap_or(0);
                let n = ferrite_world::BlockStateRegistry::biome_name(registry.as_ref(), id)
                    .unwrap_or("?")
                    .to_owned();
                *names.entry(n).or_default() += 1;
            }
        }
        eprintln!("DBG biomes {names:?}");
        {
            let code = |c: &ferrite_world::Chunk, x: u8, y: i32, z: u8| -> char {
                match c
                    .block(x, y, z)
                    .and_then(|s| ferrite_data::blocks::state(s as u16))
                    .map(|(n, _)| n)
                    .unwrap_or("")
                {
                    "minecraft:air" => '.',
                    "minecraft:lava" => 'L',
                    "minecraft:netherrack" => 'n',
                    "minecraft:nether_bricks" => 'B',
                    "minecraft:soul_sand" => 's',
                    "minecraft:soul_soil" => 'o',
                    "minecraft:gravel" => 'g',
                    "minecraft:blackstone" => 'k',
                    "minecraft:bedrock" => 'X',
                    "minecraft:nether_brick_fence" => 'F',
                    "minecraft:nether_brick_stairs" => 'S',
                    _ => '?',
                }
            };
            let mut shown = 0;
            for z in 0..16u8 {
                for x in 0..16u8 {
                    let v: String = (0..48).map(|y| code(&van, x, y, z)).collect();
                    let o: String = (0..48).map(|y| code(&ours, x, y, z)).collect();
                    if v.replace('?', "n") != o.replace('?', "n")
                        && v.contains('B') != o.contains('B')
                        || (v.matches('B').count() != o.matches('B').count() && shown < 14)
                    {
                        shown += 1;
                        eprintln!("DBG col {x},{z}\nDBG  van {v}\nDBG  our {o}");
                    }
                }
            }
        }
        let mut diff: std::collections::BTreeMap<String, (i64, i64)> = Default::default();
        let mut by_y: std::collections::BTreeMap<(String, i32), i64> = Default::default();
        for y in 0..128 {
            for z in 0..16u8 {
                for x in 0..16u8 {
                    let name = |c: &ferrite_world::Chunk| {
                        c.block(x, y, z)
                            .and_then(|s| ferrite_data::blocks::state(s as u16))
                            .map(|(n, _)| n.to_owned())
                            .unwrap_or_default()
                    };
                    let (a, b) = (name(&van), name(&ours));
                    diff.entry(a.clone()).or_default().0 += 1;
                    diff.entry(b.clone()).or_default().1 += 1;
                    if a != b {
                        *by_y.entry((format!("{a}->{b}"), y)).or_default() += 1;
                    }
                }
            }
        }
        for (name, (v, o)) in &diff {
            if v != o {
                eprintln!("DBG {name}: vanilla {v} ours {o}");
            }
        }
        let mut totals: std::collections::BTreeMap<String, (i64, i32, i32)> = Default::default();
        for ((k, y), n) in &by_y {
            let e = totals.entry(k.clone()).or_insert((0, 999, -1));
            e.0 += n;
            e.1 = e.1.min(*y);
            e.2 = e.2.max(*y);
        }
        let mut list: Vec<_> = totals.into_iter().collect();
        list.sort_by_key(|(_, v)| -v.0);
        for (k, (n, lo, hi)) in list.iter().take(25) {
            eprintln!("DBG swap {k}: {n} (y {lo}..{hi})");
        }
    }

    /// Diagnostic: every structure start recorded in the nether oracle region.
    #[test]
    #[ignore]
    fn debug_nether_starts() {
        let region = std::env::var("FERRITE_NETHER_REGION").unwrap();
        let region = ferrite_world::RegionFile::open(Path::new(&region), 0, 0).unwrap();
        for cz in 0..32 {
            for cx in 0..32 {
                let Ok(Some(bytes)) = region.read_chunk(cx, cz) else {
                    continue;
                };
                let (_, tag) = ferrite_nbt::binary::read_named(&bytes).unwrap();
                let Tag::Compound(root) = &tag else { continue };
                let Some(Tag::Compound(structures)) = root.get("structures") else {
                    continue;
                };
                let Some(Tag::Compound(starts)) = structures.get("starts") else {
                    continue;
                };
                for (id, start) in starts {
                    if let Tag::Compound(c) = start
                        && c.get("id")
                            .is_some_and(|i| matches!(i, Tag::String(s) if s != "INVALID"))
                    {
                        eprintln!("DBGSTART {id} at chunk {cx},{cz} {c:?}");
                    }
                }
            }
        }
    }

    #[test]
    #[ignore]
    fn debug_fortress_chunk() {
        let region = std::env::var("FERRITE_NETHER_REGION").unwrap();
        let (cx, cz): (i32, i32) = (
            std::env::var("CX").unwrap().parse().unwrap(),
            std::env::var("CZ").unwrap().parse().unwrap(),
        );
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vanilla/26.3/generated");
        let registry = Arc::new(RuntimeRegistry::load(&base).unwrap());
        let g = RustGenerator::with_vanilla_data(777, Arc::clone(&registry), &base);
        let region = ferrite_world::RegionFile::open(Path::new(&region), 0, 0).unwrap();
        let bytes = region.read_chunk(cx, cz).unwrap().unwrap();
        let (_, tag) = ferrite_nbt::binary::read_named(&bytes).unwrap();
        let van = ferrite_world::chunk_from_nbt(&tag, 0, 256, registry.as_ref()).unwrap();
        let ours = g.generate(Dimension::Nether, cx, cz).unwrap().chunk;
        let (_, _, a) = fortress_signature(&van);
        let (_, _, b) = fortress_signature(&ours);
        let a: std::collections::HashMap<_, _> =
            a.into_iter().map(|(x, y, z, s)| ((x, y, z), s)).collect();
        let b: std::collections::HashMap<_, _> =
            b.into_iter().map(|(x, y, z, s)| ((x, y, z), s)).collect();
        let mut only_van: std::collections::BTreeMap<i32, usize> = Default::default();
        let mut only_ours: std::collections::BTreeMap<i32, usize> = Default::default();
        let mut differ = 0;
        for (k, v) in &a {
            match b.get(k) {
                None => *only_van.entry(k.1).or_default() += 1,
                Some(w) if w != v => differ += 1,
                _ => {}
            }
        }
        for k in b.keys() {
            if !a.contains_key(k) {
                *only_ours.entry(k.1).or_default() += 1;
            }
        }
        eprintln!(
            "DBG only_van by y {only_van:?}\nDBG only_ours by y {only_ours:?}\nDBG state differs {differ}"
        );
        let name = |c: &ferrite_world::Chunk, k: (u8, i32, u8)| {
            c.block(k.0, k.1, k.2)
                .and_then(|s| ferrite_data::blocks::state(s as u16))
                .map(|(n, _)| n.to_owned())
        };
        let mut cols: Vec<_> = a.keys().filter(|k| !b.contains_key(k)).collect();
        cols.sort();
        for k in cols.iter().take(400).step_by(97) {
            eprintln!(
                "DBG missing {k:?}: ours {:?} above-ours {:?} below-ours {:?} van-above {:?}",
                name(&ours, **k),
                name(&ours, (k.0, k.1 + 1, k.2)),
                name(&ours, (k.0, k.1 - 1, k.2)),
                name(&van, (k.0, k.1 + 1, k.2))
            );
        }
        for (k, v) in &a {
            if b.get(k).is_some_and(|w| w != v) {
                let around: Vec<_> = [(-1i32, 0i32), (1, 0), (0, -1), (0, 1)]
                    .iter()
                    .map(|(dx, dz)| {
                        let (nx, nz) = (i32::from(k.0) + dx, i32::from(k.2) + dz);
                        if (0..16).contains(&nx) && (0..16).contains(&nz) {
                            van.block(nx as u8, k.1, nz as u8)
                                .and_then(|s| ferrite_data::blocks::state(s as u16))
                                .map(|(n, p)| format!("{n}{p:?}"))
                        } else {
                            None
                        }
                    })
                    .collect();
                eprintln!("DBG fence {k:?} neighbours W,E,N,S in vanilla {around:?}");
            }
        }
        let mut shown = 0;
        for (k, v) in &a {
            if b.get(k).is_some_and(|w| w != v) && shown < 6 {
                shown += 1;
                eprintln!(
                    "DBG {k:?} van={:?} ours={:?}",
                    ferrite_data::blocks::state(*v as u16),
                    ferrite_data::blocks::state(b[k] as u16)
                );
            }
        }
    }

    /// Diagnostic: every biome cell of every full oracle nether chunk, vanilla against ours.
    /// Prints the climate target and every biome tied at the minimum fitness for each cell that
    /// differs.
    #[test]
    #[ignore = "needs the oracle world"]
    fn debug_nether_biome_cells() {
        let dir = std::env::var("FERRITE_NETHER_DIR").unwrap_or_else(|_| {
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../vanilla/26.3/oracle-world-full/world/dimensions/minecraft/the_nether/region")
                .to_string_lossy()
                .into_owned()
        });
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vanilla/26.3/generated");
        let registry = Arc::new(RuntimeRegistry::load(&base).unwrap());
        let g = RustGenerator::with_vanilla_data(777, Arc::clone(&registry), &base);
        let mut files: Vec<std::path::PathBuf> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "mca"))
            .collect();
        files.sort();
        let (mut chunks, mut cells, mut diff) = (0usize, 0usize, 0usize);
        let mut shown = 0usize;
        for path in &files {
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            let parts: Vec<&str> = name.trim_end_matches(".mca").split('.').collect();
            let (rx, rz): (i32, i32) = (parts[1].parse().unwrap(), parts[2].parse().unwrap());
            let region = ferrite_world::RegionFile::open(path, rx, rz).unwrap();
            for lz in 0..32 {
                for lx in 0..32 {
                    let (cx, cz) = (rx * 32 + lx, rz * 32 + lz);
                    let Ok(Some(bytes)) = region.read_chunk(cx, cz) else {
                        continue;
                    };
                    let (_, tag) = ferrite_nbt::binary::read_named(&bytes).unwrap();
                    if !matches!(&tag, Tag::Compound(c)
                        if matches!(c.get("Status"), Some(Tag::String(s)) if s.ends_with("full")))
                    {
                        continue;
                    }
                    let van =
                        ferrite_world::chunk_from_nbt(&tag, 0, 256, registry.as_ref()).unwrap();
                    let ours = g.generate(Dimension::Nether, cx, cz).unwrap().chunk;
                    chunks += 1;
                    for (sy, (a, b)) in van
                        .sections()
                        .iter()
                        .zip(ours.sections().iter())
                        .enumerate()
                    {
                        for i in 0..64 {
                            let (va, vb) = (
                                a.biomes().get(i).unwrap_or(0),
                                b.biomes().get(i).unwrap_or(0),
                            );
                            cells += 1;
                            if va == vb {
                                continue;
                            }
                            diff += 1;
                            if shown >= 400 {
                                continue;
                            }
                            shown += 1;
                            let by = i / 16;
                            let rem = i % 16;
                            let (bz, bx) = (rem / 4, rem % 4);
                            let wx = cx * 16 + bx as i32 * 4;
                            let wy = sy as i32 * 16 + by as i32 * 4;
                            let wz = cz * 16 + bz as i32 * 4;
                            let target = g.nether_gen().climate_target(wx, wy, wz);
                            let name_of = |id: u32| {
                                ferrite_world::BlockStateRegistry::biome_name(registry.as_ref(), id)
                                    .unwrap_or("?")
                                    .to_owned()
                            };
                            let q = target.map(ferrite_worldgen::biome::quantize);
                            let mut best = i64::MAX;
                            let mut ties = Vec::new();
                            for (p, id) in &g.nether_gen().settings.biome_source.entries {
                                let d = p.fitness(q);
                                if d < best {
                                    best = d;
                                    ties.clear();
                                }
                                if d == best {
                                    ties.push((name_of(*id), d));
                                }
                            }
                            eprintln!(
                                "DBGNET chunk ({cx},{cz}) sec {sy} cell {i} block ({wx},{wy},{wz}) van {} ours {} q {:?} best {best} ties {ties:?}",
                                name_of(va),
                                name_of(vb),
                                (q[0], q[1]),
                            );
                        }
                    }
                }
            }
        }
        eprintln!("DBGNET chunks {chunks} cells {cells} diff {diff}");
    }

    /// Every block (not only fortress blocks) inside the piece boxes of every fortress that
    /// reaches a full oracle chunk, vanilla against ours. `FERRITE_NETHER_REGIONS=<r.x.z.mca,..>`;
    /// `FORTRESS_PER_CHUNK=1` lists the worst chunks, `FORTRESS_KIND=<name>` limits the report to
    /// one piece kind.
    #[test]
    #[ignore = "needs an oracle world"]
    fn debug_fortress_boxes() {
        let files = std::env::var("FERRITE_NETHER_REGIONS").unwrap();
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vanilla/26.3/generated");
        let registry = Arc::new(RuntimeRegistry::load(&base).unwrap());
        let g = RustGenerator::with_vanilla_data(777, Arc::clone(&registry), &base);
        let name_of = |c: &ferrite_world::Chunk, x: u8, y: i32, z: u8| {
            c.block(x, y, z)
                .and_then(|s| ferrite_data::blocks::state(s as u16))
                .map_or_else(
                    || "?".to_owned(),
                    |(n, p)| format!("{}{p:?}", n.trim_start_matches("minecraft:")),
                )
        };
        let (mut total, mut wrong, mut chunks) = (0usize, 0usize, 0usize);
        let mut by_kind: HashMap<String, (usize, usize)> = HashMap::new();
        let mut kinds: HashMap<(String, String), usize> = HashMap::new();
        let mut per_chunk: Vec<(usize, i32, i32)> = Vec::new();
        let mut hist: std::collections::BTreeMap<String, (usize, usize)> = Default::default();
        let (mut piece_cells, mut piece_wrong) = (0usize, 0usize);
        for file in files.split(',') {
            let name = Path::new(file)
                .file_name()
                .unwrap()
                .to_string_lossy()
                .into_owned();
            let parts: Vec<&str> = name.trim_end_matches(".mca").split('.').collect();
            let (rx, rz): (i32, i32) = (parts[1].parse().unwrap(), parts[2].parse().unwrap());
            let region = ferrite_world::RegionFile::open(Path::new(file), rx, rz).unwrap();
            for lz in 0..32 {
                for lx in 0..32 {
                    let (cx, cz) = (rx * 32 + lx, rz * 32 + lz);
                    let Ok(Some(bytes)) = region.read_chunk(cx, cz) else {
                        continue;
                    };
                    let (_, tag) = ferrite_nbt::binary::read_named(&bytes).unwrap();

                    // `FORTRESS_FULL_ONLY=1` skips chunks whose neighbours had not yet written
                    // their features into them.
                    let full_only = std::env::var("FORTRESS_FULL_ONLY").is_ok();
                    if !matches!(&tag, Tag::Compound(c)
                        if matches!(c.get("Status"), Some(Tag::String(s)) if s.ends_with("full")
                            || (!full_only && (s.ends_with("features")
                            || s.ends_with("light")
                            || s.ends_with("spawn")))))
                    {
                        continue;
                    }
                    let pieces = g.fortress_pieces_near(cx, cz);
                    if !pieces.iter().any(|p| {
                        p.bounds[0] <= cx * 16 + 15
                            && p.bounds[3] >= cx * 16
                            && p.bounds[2] <= cz * 16 + 15
                            && p.bounds[5] >= cz * 16
                    }) {
                        continue;
                    }
                    let van =
                        ferrite_world::chunk_from_nbt(&tag, 0, 256, registry.as_ref()).unwrap();
                    let ours = g.generate(Dimension::Nether, cx, cz).unwrap().chunk;
                    chunks += 1;
                    if let Ok(at) = std::env::var("FORTRESS_COLUMNS") {
                        // `FORTRESS_COLUMNS=wx0,wz0,wx1,wz1`: y 30..80 of every column in the box.
                        let v: Vec<i32> = at.split(',').map(|v| v.parse().unwrap()).collect();
                        let code = |c: &ferrite_world::Chunk, x: u8, y: i32, z: u8| -> char {
                            match name_of(c, x, y, z).split('[').next().unwrap_or("") {
                                "air" => '.',
                                "lava" => 'L',
                                "netherrack" => 'n',
                                "nether_bricks" => 'B',
                                "soul_sand" => 's',
                                "basalt" => 'b',
                                "blackstone" => 'k',
                                "magma_block" => 'm',
                                "nether_brick_fence" => 'F',
                                "nether_brick_stairs" => 'S',
                                _ => '?',
                            }
                        };
                        for wz in v[1]..=v[3] {
                            for wx in v[0]..=v[2] {
                                if wx.div_euclid(16) == cx && wz.div_euclid(16) == cz {
                                    let (x, z) = (wx.rem_euclid(16) as u8, wz.rem_euclid(16) as u8);
                                    let a: String = (30..80).map(|y| code(&van, x, y, z)).collect();
                                    let b: String =
                                        (30..80).map(|y| code(&ours, x, y, z)).collect();
                                    if a != b {
                                        eprintln!(
                                            "DBGCOL {wx},{wz}\nDBGCOL  van {a}\nDBGCOL  our {b}"
                                        );
                                    }
                                }
                            }
                        }
                    }
                    if std::env::var("FORTRESS_HIST").is_ok() {
                        for z in 0..16u8 {
                            for x in 0..16u8 {
                                for y in 0..256 {
                                    let key = |c: &ferrite_world::Chunk| {
                                        name_of(c, x, y, z).split('[').next().unwrap().to_owned()
                                    };
                                    hist.entry(key(&van)).or_default().0 += 1;
                                    hist.entry(key(&ours)).or_default().1 += 1;
                                }
                            }
                        }
                    }
                    let mut chunk_wrong = 0usize;
                    for z in 0..16u8 {
                        for x in 0..16u8 {
                            let (wx, wz) = (cx * 16 + i32::from(x), cz * 16 + i32::from(z));
                            for y in 0..256 {
                                let Some(piece) = pieces.iter().find(|p| {
                                    let b = p.bounds;
                                    wx >= b[0]
                                        && wx <= b[3]
                                        && y >= b[1]
                                        && y <= b[4]
                                        && wz >= b[2]
                                        && wz <= b[5]
                                }) else {
                                    continue;
                                };
                                let kind = format!("{:?}", piece.kind);
                                if std::env::var("FORTRESS_KIND").is_ok_and(|k| k != kind) {
                                    continue;
                                }
                                total += 1;
                                let e = by_kind.entry(kind).or_default();
                                e.0 += 1;
                                let (a, b) = (name_of(&van, x, y, z), name_of(&ours, x, y, z));
                                let own = |n: &str| {
                                    matches!(
                                        n.split('[').next().unwrap_or(""),
                                        "nether_bricks"
                                            | "nether_brick_fence"
                                            | "nether_brick_stairs"
                                            | "chest"
                                            | "spawner"
                                    )
                                };
                                if own(&a) || own(&b) {
                                    piece_cells += 1;
                                    piece_wrong += usize::from(a != b);
                                }
                                if a != b {
                                    wrong += 1;
                                    chunk_wrong += 1;
                                    e.1 += 1;
                                    if std::env::var("FORTRESS_CELLS").is_ok_and(|v| {
                                        v.split('>').collect::<Vec<_>>().as_slice().eq(&[
                                            a.split('[').next().unwrap(),
                                            b.split('[').next().unwrap(),
                                        ])
                                    }) {
                                        eprintln!(
                                            "DBGFORTCELL {wx},{y},{wz} {:?} {a} -> {b}",
                                            piece.kind
                                        );
                                    }
                                    *kinds.entry((a, b)).or_default() += 1;
                                }
                            }
                        }
                    }
                    per_chunk.push((chunk_wrong, cx, cz));
                }
            }
        }
        eprintln!(
            "DBGFORT chunks {chunks} total {total} wrong {wrong} exact {:.2}%",
            100.0 * (total - wrong) as f64 / total.max(1) as f64
        );
        eprintln!(
            "DBGFORT piece blocks (bricks, fences, stairs, chests, spawners): {piece_wrong} wrong of {piece_cells} cells where either side has one"
        );
        let mut top: Vec<_> = kinds.into_iter().collect();
        top.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
        for ((a, b), n) in top.iter().take(30) {
            eprintln!("DBGFORT  vanilla {a} ours {b}: {n}");
        }
        let mut kinds: Vec<_> = by_kind.into_iter().collect();
        kinds.sort_by_key(|(_, v)| std::cmp::Reverse(v.1));
        for (k, (t, w)) in kinds {
            eprintln!("DBGFORT kind {k}: {w} wrong of {t}");
        }
        for (name, (v, o)) in &hist {
            if v.abs_diff(*o) * 50 > *v.max(o) {
                eprintln!("DBGFORTHIST {name}: vanilla {v} ours {o}");
            }
        }
        if std::env::var("FORTRESS_PER_CHUNK").is_ok() {
            per_chunk.sort_by_key(|w| std::cmp::Reverse(w.0));
            for (n, cx, cz) in per_chunk.iter().take(15) {
                eprintln!("DBGFORT chunk {cx},{cz}: {n} wrong");
            }
        }
    }

    #[test]
    #[ignore]
    fn print_fortress_start() {
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vanilla/26.3/generated");
        let registry = Arc::new(RuntimeRegistry::load(&base).unwrap());
        let g = RustGenerator::with_vanilla_data(777, Arc::clone(&registry), &base);
        let spec = STRUCTURE_SPECS
            .iter()
            .find(|s| s.id == "minecraft:fortress")
            .unwrap();
        for rx in -3..3 {
            for rz in -3..3 {
                if let Some((cx, cz)) = g.spec_start_chunk(spec, rx, rz) {
                    let p = fortress::pieces(777, cx, cz);
                    eprintln!("FORT {cx} {cz} pieces={}", p.len());
                }
            }
        }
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

    #[test]
    #[ignore = "temporary measurement harness"]
    fn debug_ruined_portal_box() {
        use std::collections::BTreeMap;
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vanilla/26.3/generated");
        let registry = Arc::new(RuntimeRegistry::load(&base).unwrap());
        let env = |name: &str| std::env::var(name).ok();
        let seed = env("PORTAL_SEED")
            .as_deref()
            .and_then(|s| s.parse::<i64>().ok())
            .unwrap_or(-540_760_265i64) as u64;
        let g = RustGenerator::with_vanilla_data(seed, Arc::clone(&registry), &base);
        let world = env("PORTAL_WORLD").unwrap_or_else(|| {
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../vanilla/26.3/fixture-world")
                .display()
                .to_string()
        });
        let (cx, cz) = env("PORTAL_CHUNK")
            .as_deref()
            .map(|raw| {
                let mut parts = raw.split(',').map(|p| p.trim().parse::<i32>().unwrap());
                (parts.next().unwrap(), parts.next().unwrap())
            })
            .unwrap_or((1, 1));
        let (rx, rz) = (cx.div_euclid(32), cz.div_euclid(32));
        let path = Path::new(&world).join(format!(
            "world/dimensions/minecraft/overworld/region/r.{rx}.{rz}.mca"
        ));
        let region = ferrite_world::RegionFile::open(&path, rx, rz).unwrap();
        let bytes = region
            .read_chunk(cx.rem_euclid(32), cz.rem_euclid(32))
            .unwrap()
            .unwrap_or_else(|| panic!("vanilla chunk ({cx},{cz}) in {}", path.display()));
        let (_, tag) = ferrite_nbt::binary::read_named(&bytes).unwrap();
        let van = ferrite_world::chunk_from_nbt(&tag, -64, 384, registry.as_ref()).unwrap();
        let ours = g.generate(Dimension::Overworld, cx, cz).unwrap().chunk;
        let name = |c: &ferrite_world::Chunk, x: u8, y: i32, z: u8| {
            c.block(x, y, z)
                .and_then(|s| ferrite_data::blocks::state(s as u16))
                .map_or("?", |(n, _)| n.trim_start_matches("minecraft:"))
        };
        // `PORTAL_BOX=x0,y0,z0,x1,y1,z1` in world coordinates; `PORTAL_FULL_CHUNK=1` compares
        // the whole chunk instead (local coordinates, every section).
        let (x0, y0, z0, x1, y1, z1) = if env("PORTAL_FULL_CHUNK").is_some() {
            (
                cx * 16,
                van.min_y(),
                cz * 16,
                cx * 16 + 15,
                van.min_y() + van.height_blocks() as i32 - 1,
                cz * 16 + 15,
            )
        } else {
            let default = format!(
                "{},{},{},{},{},{}",
                cx * 16 + 1,
                38,
                cz * 16,
                cx * 16 + 14,
                46,
                cz * 16 + 8
            );
            let raw = env("PORTAL_BOX").unwrap_or(default);
            let mut parts = raw.split(',').map(|p| p.trim().parse::<i32>().unwrap());
            (
                parts.next().unwrap(),
                parts.next().unwrap(),
                parts.next().unwrap(),
                parts.next().unwrap(),
                parts.next().unwrap(),
                parts.next().unwrap(),
            )
        };
        let mut total = 0usize;
        let mut same = 0usize;
        let mut pairs: BTreeMap<(String, String), usize> = BTreeMap::new();
        let mut coords: BTreeMap<(String, String), Vec<[i32; 3]>> = BTreeMap::new();
        for y in y0..=y1 {
            for z in z0..=z1 {
                for x in x0..=x1 {
                    total += 1;
                    let a = name(&van, (x & 15) as u8, y, (z & 15) as u8);
                    let b = name(&ours, (x & 15) as u8, y, (z & 15) as u8);
                    if std::env::var_os("FERRITE_DEBUG_SPREAD").is_some()
                        && (a == "netherrack"
                            || b == "netherrack"
                            || a == "magma_block"
                            || b == "magma_block")
                    {
                        eprintln!("VCELL {x},{y},{z} vanilla {a} ours {b}");
                    }
                    if std::env::var_os("FERRITE_DEBUG_CELLS").is_some()
                        && (a.starts_with("kelp")
                            || b.starts_with("kelp")
                            || a.starts_with("seagrass")
                            || b.starts_with("seagrass")
                            || a.starts_with("tall_seagrass")
                            || b.starts_with("tall_seagrass"))
                    {
                        eprintln!("CELL {x},{y},{z} vanilla {a} ours {b}");
                    }
                    if a == b {
                        same += 1;
                    } else {
                        let e = pairs.entry((a.to_owned(), b.to_owned())).or_default();
                        *e += 1;
                        coords
                            .entry((a.to_owned(), b.to_owned()))
                            .or_default()
                            .push([x, y, z]);
                    }
                }
            }
        }
        eprintln!(
            "PORTAL chunk ({cx},{cz}) box {x0},{y0},{z0}..{x1},{y1},{z1} total {total} same {same} diff {}",
            total - same
        );
        let terrain = g.terrain_of(cx, cz);
        let terrain_name = |x: i32, y: i32, z: i32| -> &'static str {
            let Ok(layer) = usize::try_from(y - terrain.min_y) else {
                return "?";
            };
            let col = ((z & 15) * 16 + (x & 15)) as usize;
            terrain
                .blocks
                .get(layer * 256 + col)
                .and_then(|s| ferrite_data::blocks::state(*s))
                .map_or("?", |(n, _)| n.trim_start_matches("minecraft:"))
        };
        for ((a, b), n) in pairs {
            let at = coords
                .get(&(a.clone(), b.clone()))
                .map(|v| v.iter().take(8).collect::<Vec<_>>())
                .unwrap_or_default();
            let with_terrain: Vec<_> = at
                .iter()
                .map(|[x, y, z]| (*x, *y, *z, terrain_name(*x, *y, *z)))
                .collect();
            eprintln!("PAIR vanilla {a:22} ours {b:22} {n:4} terrain {with_terrain:?}");
        }
        // Compare the decoration stream with the vanilla xoroshiro port.
        let mut rr = ore_features::decoration_random(seed, cx, cz, 33, 4);
        let adj = rr.next_i32_bound(3);
        let doubles: Vec<f64> = (0..6).map(|_| rr.next_f64()).collect();
        eprintln!("RNG adj {adj} doubles {doubles:?}");
        let structure = env("PORTAL_STRUCTURE").unwrap_or_else(|| "ruined_portal_ocean".to_owned());
        if let Some(pieces) = g.template_pieces(Dimension::Overworld, &structure, cx, cz) {
            for p in &pieces {
                eprintln!(
                    "PIECE {} origin {:?} bounds {:?} rot {} mirror {} mossiness {} overgrown {} air_pocket {} ocean_floor {} feature {}",
                    p.location,
                    p.origin,
                    p.bounds,
                    p.rotation,
                    p.mirror,
                    p.mossiness,
                    p.overgrown,
                    p.air_pocket,
                    p.ocean_floor,
                    p.feature_index
                );
            }
        }
    }
}
