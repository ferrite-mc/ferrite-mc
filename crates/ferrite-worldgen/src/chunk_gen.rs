//! Noise-based chunk generator using 4x8x4 trilinear density interpolation.

use std::sync::Arc;

use ferrite_world::{BlockInfo, Chunk};

use crate::aquifer::{Aquifer, AquiferConfig, Fluid};
use crate::biome::{ClimateSampler, EndBiomeSource, MultiNoiseBiomeSource};
use crate::density::{Axis, BinaryOp, DensityFunction, EvalCache, FunctionContext, NoiseMap};
use crate::noise::{NormalNoise, SimplexNoise};
use crate::random::{
    LegacyPositionalFactory, LegacyRandom, NoiseFactory, NoiseRandom, PositionalRandomFactory,
    XoroshiroRandom,
};

thread_local! {
    static EVAL_CACHE_POOL: std::cell::RefCell<EvalCache> =
        std::cell::RefCell::new(EvalCache::new(0));
}

struct EvalCacheGuard(Option<EvalCache>);

impl std::ops::Deref for EvalCacheGuard {
    type Target = EvalCache;
    fn deref(&self) -> &Self::Target {
        self.0.as_ref().expect("EvalCache present")
    }
}

impl std::ops::DerefMut for EvalCacheGuard {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.0.as_mut().expect("EvalCache present")
    }
}

impl Drop for EvalCacheGuard {
    fn drop(&mut self) {
        if let Some(cache) = self.0.take() {
            let _ = EVAL_CACHE_POOL.try_with(|cell| {
                if let Ok(mut slot) = cell.try_borrow_mut() {
                    *slot = cache;
                }
            });
        }
    }
}

fn take_eval_cache(count: usize) -> EvalCacheGuard {
    let mut cache = EVAL_CACHE_POOL
        .try_with(|cell| {
            cell.try_borrow_mut()
                .map(|mut slot| std::mem::replace(&mut *slot, EvalCache::new(0)))
                .unwrap_or_else(|_| EvalCache::new(count))
        })
        .unwrap_or_else(|_| EvalCache::new(count));
    cache.reset(count);
    EvalCacheGuard(Some(cache))
}

fn with_eval_cache<R>(count: usize, f: impl FnOnce(&mut EvalCache) -> R) -> R {
    let mut guard = take_eval_cache(count);
    f(&mut guard)
}

/// Target Minecraft dimension rules for chunk height, bedrock, fluid, and surface placement.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DimensionKind {
    #[default]
    Overworld,
    Nether,
    End,
}

/// Block state IDs needed by the base terrain & surface pass.
#[derive(Debug, Clone, Copy, Default)]
pub struct TerrainPalette {
    pub air: u16,
    /// What the carvers leave behind; `0` (unset) falls back to `air`.
    pub cave_air: u16,
    pub stone: u16,
    pub deepslate: u16,
    pub bedrock: u16,
    pub water: u16,
    pub grass_block: u16,
    pub dirt: u16,
    pub sand: u16,
    pub netherrack: u16,
    pub lava: u16,
    pub end_stone: u16,
    pub red_sand: u16,
    pub terracotta: u16,
    pub snow_block: u16,
    pub gravel: u16,
    pub podzol: u16,
    pub mycelium: u16,
    pub soul_sand: u16,
    pub crimson_nylium: u16,
    pub warped_nylium: u16,
    pub blackstone: u16,
    pub basalt: u16,
}

/// Pre-resolved biome ID sets used by the fast surface pass.
#[derive(Debug, Clone, Default)]
pub struct SurfaceBiomeIds {
    pub sandy: Vec<u32>,
    pub badlands: Vec<u32>,
    pub snowy: Vec<u32>,
    pub podzol: Vec<u32>,
    pub mycelium: Vec<u32>,
    pub crimson: Vec<u32>,
    pub warped: Vec<u32>,
    pub soul_sand: Vec<u32>,
    pub basalt: Vec<u32>,
}

impl SurfaceBiomeIds {
    #[inline]
    fn has_nether(&self) -> bool {
        !(self.crimson.is_empty()
            && self.warped.is_empty()
            && self.soul_sand.is_empty()
            && self.basalt.is_empty())
    }
}

/// The positional random of a `vertical_gradient` surface condition (`bedrock_floor`/`roof`).
enum GradientRandom {
    Xoroshiro(PositionalRandomFactory),
    Legacy(LegacyPositionalFactory),
}

impl GradientRandom {
    /// `RandomState.getOrCreateRandomFactory(name)` for a world seed.
    fn new(seed: u64, legacy: bool, name: &str) -> Self {
        if legacy {
            let mut base = LegacyRandom::new(seed);
            let factory = base.fork_positional_rng();
            let mut named = factory.hash_of(name);
            Self::Legacy(named.fork_positional_rng())
        } else {
            let mut base = XoroshiroRandom::from_seed(seed);
            let factory = base.fork_positional();
            let mut named = factory.from_hash_of(name);
            Self::Xoroshiro(named.fork_positional())
        }
    }

    /// `VerticalGradientConditionSource`: true at and below `true_y`, false at and above
    /// `false_y`, a position-seeded chance in between.
    fn test(&self, x: i32, y: i32, z: i32, true_y: i32, false_y: i32) -> bool {
        if y <= true_y {
            return true;
        }
        if y >= false_y {
            return false;
        }
        let probability = 1.0 + f64::from(y - true_y) / f64::from(false_y - true_y) * (0.0 - 1.0);
        let value = match self {
            Self::Xoroshiro(f) => f.at(x, y, z).next_f32(),
            Self::Legacy(f) => f.at(x, y, z).next(24) as f32 / (1 << 24) as f32,
        };
        f64::from(value) < probability
    }
}

/// Configuration for a noise-based dimension (e.g. Overworld `-64..320`, sea level `63`).
#[derive(Debug, Clone)]
pub struct NoiseGeneratorSettings {
    pub dimension: DimensionKind,
    pub min_y: i32,
    pub height: i32,
    pub gen_height: i32,
    pub sea_level: i32,
    pub cell_w: usize,
    pub cell_h: usize,
    pub final_density: DensityFunction,
    /// Vanilla's aquifer (overworld only); `None` fills below sea level with the default fluid.
    pub aquifer: Option<Arc<AquiferConfig>>,
    /// The carvers of the dimension's biomes, applied after the terrain fill.
    pub carvers: Vec<crate::carver::Carver>,
    /// The compiled `material_rule` (bedrock, surface layers); `None` keeps the approximate pass.
    pub material: Option<Arc<crate::material::MaterialSystem>>,
    /// The unsmoothed `preliminary_surface_level` density (overworld `chunk_surface_level`).
    pub preliminary_surface: Option<DensityFunction>,
    /// The compiled `ore_vein` rules' density functions (overworld copper and iron veins).
    pub ore_veins: Vec<crate::ore_vein::OreVeinFunctions>,
    pub climate: ClimateSampler,
    pub biome_source: MultiNoiseBiomeSource,
    pub end_biomes: Option<EndBiomeSource>,
    pub surface_biomes: SurfaceBiomeIds,
    pub palette: TerrainPalette,
}

/// The 2D climate channels of a quart column and its best `depth == 0` biome with distance.
type QuartColumn = ([f32; 6], Option<(u32, i64)>);

/// Global bits of the biome palette of generated chunks. 26.3 has 67 biomes, so ids reach 66 and
/// need 7 bits (the runtime registry's `biome_bits`); with 6 bits every id >= 64 was refused by
/// `set_biomes_u32` and silently left at biome 0 (`badlands`).
const GENERATED_BIOME_BITS: u8 = 7;

/// The world access of the surface build: biomes from the climate sampler and the preliminary
/// surface level of the chunk.
struct GenSurfaceEnv<'a> {
    generator: &'a NoiseChunkGenerator,
    cache: &'a mut EvalCache,
    /// Flat `6 x 6 x quart_height` biome cache (`u32::MAX` = uncomputed) for the chunk's quart range.
    biomes_grid: Vec<u32>,
    /// Flat `6 x 6` per-quart-column 2D climate cache.
    columns_grid: [Option<QuartColumn>; 36],
    /// Fallback maps for any out-of-range quart coordinates.
    biomes_extra: std::collections::HashMap<(i32, i32, i32), u32>,
    columns_extra: std::collections::HashMap<(i32, i32), QuartColumn>,
    base_x: i32,
    base_z: i32,
    min_quart_x: i32,
    min_quart_z: i32,
    /// `chunk_surface_level` at the four chunk corners (`[x][z]`).
    corners: Option<[[f32; 2]; 2]>,
    min_quart_y: i32,
    max_quart_y: i32,
    veins: crate::ore_vein::VeinGrids,
    /// Per vein: the `y` gate of its density function (`None` = not built yet,
    /// `Some(None)` = the tree has no `y`-only top level range).
    vein_gates: Vec<Option<Option<crate::ore_vein::VeinFast<'a>>>>,
}

impl<'a> GenSurfaceEnv<'a> {
    /// The shortcuts of vein `vein`'s density function, built on first use.
    fn vein_gate(&mut self, vein: usize) -> Option<&crate::ore_vein::VeinFast<'a>> {
        if self.vein_gates.len() <= vein {
            self.vein_gates.resize_with(vein + 1, || None);
        }
        if self.vein_gates[vein].is_none() {
            let generator = self.generator;
            let gate = generator
                .settings
                .ore_veins
                .get(vein)
                .and_then(|functions| {
                    let min_y = generator.settings.min_y;
                    let mut ctx = crate::ore_vein::VeinContext {
                        noises: &generator.noises,
                        cache: &mut *self.cache,
                        base_x: self.base_x,
                        base_z: self.base_z,
                        min_y,
                    };
                    crate::ore_vein::VeinFast::build(
                        &functions.density,
                        &mut ctx,
                        min_y,
                        min_y + generator.settings.height - 1,
                    )
                });
            self.vein_gates[vein] = Some(gate);
        }
        self.vein_gates[vein].as_ref().and_then(Option::as_ref)
    }

    fn vein_value(
        &mut self,
        vein: usize,
        x: i32,
        y: i32,
        z: i32,
        pick: fn(&crate::ore_vein::OreVeinFunctions) -> &DensityFunction,
    ) -> f32 {
        let generator = self.generator;
        let Some(functions) = generator.settings.ore_veins.get(vein) else {
            return 0.0;
        };
        let mut ctx = crate::ore_vein::VeinContext {
            noises: &generator.noises,
            cache: &mut *self.cache,
            base_x: self.base_x,
            base_z: self.base_z,
            min_y: generator.settings.min_y,
        };
        crate::ore_vein::sample_block(&mut self.veins, &mut ctx, pick(functions), x, y, z)
    }
}

impl crate::material::SurfaceEnv for GenSurfaceEnv<'_> {
    #[inline]
    fn uniform_quart_biome(&self, px: i32, py: i32, pz: i32) -> Option<u32> {
        let dx = px - self.min_quart_x;
        let dz = pz - self.min_quart_z;
        if !(0..5).contains(&dx) || !(0..5).contains(&dz) {
            return None;
        }
        let py0 = py.clamp(self.min_quart_y, self.max_quart_y);
        let py1 = (py + 1).clamp(self.min_quart_y, self.max_quart_y);
        let dy0 = (py0 - self.min_quart_y) as usize;
        let base0 = (dy0 * 6 + dz as usize) * 6 + dx as usize;
        let b = self.biomes_grid[base0];
        if b == u32::MAX
            || self.biomes_grid[base0 + 1] != b
            || self.biomes_grid[base0 + 6] != b
            || self.biomes_grid[base0 + 7] != b
        {
            return None;
        }
        if py1 != py0 {
            let dy1 = (py1 - self.min_quart_y) as usize;
            let base1 = (dy1 * 6 + dz as usize) * 6 + dx as usize;
            if self.biomes_grid[base1] != b
                || self.biomes_grid[base1 + 1] != b
                || self.biomes_grid[base1 + 6] != b
                || self.biomes_grid[base1 + 7] != b
            {
                return None;
            }
        }
        Some(b)
    }

    #[inline]
    fn noise_biome(&mut self, quart_x: i32, quart_y: i32, quart_z: i32) -> u32 {
        let quart_y = quart_y.clamp(self.min_quart_y, self.max_quart_y);
        let dx = quart_x - self.min_quart_x;
        let dz = quart_z - self.min_quart_z;
        let in_grid = (0..6).contains(&dx) && (0..6).contains(&dz);
        let grid_idx = if in_grid {
            let dy = (quart_y - self.min_quart_y) as usize;
            let idx = (dy * 6 + dz as usize) * 6 + dx as usize;
            let cached = self.biomes_grid[idx];
            if cached != u32::MAX {
                return cached;
            }
            Some(idx)
        } else {
            if let Some(&biome) = self.biomes_extra.get(&(quart_x, quart_y, quart_z)) {
                return biome;
            }
            None
        };
        let (wx, wy, wz) = (quart_x << 2, quart_y << 2, quart_z << 2);
        let generator = self.generator;
        let settings = &generator.settings;
        let biome = if settings.end_biomes.is_none()
            && !settings.climate.horizontal_channels_depend_on_y()
        {
            // The same column shortcut as the chunk's biome grid: one R-tree search per column
            // finds the best `depth == 0` biome, and only cave biomes are tested per height.
            let ctx_2d = FunctionContext::new(wx, settings.sea_level + 4, wz);
            let (base_2d, col_zero) = if in_grid {
                let col_idx = dz as usize * 6 + dx as usize;
                if let Some(entry) = self.columns_grid[col_idx] {
                    entry
                } else {
                    let base_2d = settings.climate.sample_2d_channels_cached(
                        ctx_2d,
                        &generator.noises,
                        self.cache,
                    );
                    let entry = (
                        base_2d,
                        settings.biome_source.find_zero_depth_column_biome(base_2d),
                    );
                    self.columns_grid[col_idx] = Some(entry);
                    entry
                }
            } else {
                *self
                    .columns_extra
                    .entry((quart_x, quart_z))
                    .or_insert_with(|| {
                        let base_2d = settings.climate.sample_2d_channels_cached(
                            ctx_2d,
                            &generator.noises,
                            self.cache,
                        );
                        (
                            base_2d,
                            settings.biome_source.find_zero_depth_column_biome(base_2d),
                        )
                    })
            };
            let target = settings.climate.sample_depth_with_2d(
                FunctionContext::new(wx, wy, wz),
                &generator.noises,
                self.cache,
                base_2d,
            );
            match col_zero {
                Some((zero_biome, zero_dist)) => settings
                    .biome_source
                    .find_biome_with_column_zero_depth(target, zero_biome, zero_dist),
                None => generator.biome_from_sample(wx, wz, target),
            }
        } else {
            let target = settings.climate.sample_cached(
                FunctionContext::new(wx, wy, wz),
                &generator.noises,
                self.cache,
            );
            generator.biome_from_sample(wx, wz, target)
        };
        if let Some(idx) = grid_idx {
            self.biomes_grid[idx] = biome;
        } else {
            self.biomes_extra.insert((quart_x, quart_y, quart_z), biome);
        }
        biome
    }

    fn vein_density(&mut self, vein: usize, x: i32, y: i32, z: i32) -> f32 {
        if self.vein_gate(vein).is_some() {
            let generator = self.generator;
            let mut ctx = crate::ore_vein::VeinContext {
                noises: &generator.noises,
                cache: &mut *self.cache,
                base_x: self.base_x,
                base_z: self.base_z,
                min_y: generator.settings.min_y,
            };
            let gate = self.vein_gates[vein].as_ref().and_then(Option::as_ref);
            if let Some(value) = gate.and_then(|g| g.quick(&mut self.veins, &mut ctx, x, y, z)) {
                return value;
            }
        }
        self.vein_value(vein, x, y, z, |v| &v.density)
    }

    fn vein_may_apply(&mut self, vein: usize, y: i32) -> bool {
        // `OreVeinRule` only places blocks where the density is positive.
        !self
            .vein_gate(vein)
            .and_then(|gate| gate.y.constant_at(y))
            .is_some_and(|value| value <= 0.0)
    }

    fn vein_richness(&mut self, vein: usize, x: i32, y: i32, z: i32) -> f32 {
        self.vein_value(vein, x, y, z, |v| &v.richness)
    }

    fn vein_filler_gap(&mut self, vein: usize, x: i32, y: i32, z: i32) -> f32 {
        self.vein_value(vein, x, y, z, |v| &v.filler_gap)
    }

    fn preliminary_surface(&mut self, block_x: i32, block_z: i32) -> f32 {
        let Some(function) = &self.generator.settings.preliminary_surface else {
            return 0.0;
        };
        let corners = *self.corners.get_or_insert_with(|| {
            let mut c = [[0.0f32; 2]; 2];
            for (ix, row) in c.iter_mut().enumerate() {
                for (iz, value) in row.iter_mut().enumerate() {
                    *value = function.compute_cached(
                        FunctionContext::new(
                            self.base_x + ix as i32 * 16,
                            0,
                            self.base_z + iz as i32 * 16,
                        ),
                        &self.generator.noises,
                        self.cache,
                    ) as f32;
                }
            }
            c
        });
        let lerp = |a: f32, p0: f32, p1: f32| p0 + a * (p1 - p0);
        let ax = (block_x - self.base_x) as f32 * (1.0 / 16.0);
        let az = (block_z - self.base_z) as f32 * (1.0 / 16.0);
        let v0 = lerp(az, corners[0][0], corners[0][1]);
        let v1 = lerp(az, corners[1][0], corners[1][1]);
        lerp(ax, v0, v1)
    }
}

/// Vanilla-style noise chunk generator with cell density interpolation.
#[derive(Debug, Clone)]
pub struct NoiseChunkGenerator {
    pub seed: u64,
    pub noises: NoiseMap,
    pub cache_count: usize,
    pub settings: NoiseGeneratorSettings,
}

impl NoiseChunkGenerator {
    /// Creates a default Overworld-like generator for `seed` with the given `palette`.
    pub fn overworld(
        seed: u64,
        palette: TerrainPalette,
        biome_source: MultiNoiseBiomeSource,
    ) -> Self {
        let mut rng = XoroshiroRandom::from_seed(seed);
        let mut noises = NoiseMap::new();
        for (name, first_oct, amps) in [
            (
                "minecraft:temperature",
                -10,
                &[1.5, 0.0, 1.0, 0.0, 0.0, 0.0][..],
            ),
            (
                "minecraft:vegetation",
                -8,
                &[1.0, 1.0, 0.0, 0.0, 0.0, 0.0][..],
            ),
            (
                "minecraft:continentalness",
                -9,
                &[1.0, 1.0, 2.0, 2.0, 2.0, 1.0, 1.0, 1.0, 1.0][..],
            ),
            ("minecraft:erosion", -9, &[1.0, 1.0, 0.0, 1.0, 1.0][..]),
            ("minecraft:ridge", -7, &[1.0, 2.0, 1.0, 0.0, 0.0, 0.0][..]),
            (
                "minecraft:jagged",
                -16,
                &[
                    1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0,
                ][..],
            ),
        ] {
            let mut n_rng = rng.fork();
            noises.insert(
                name.to_string(),
                Arc::new(NormalNoise::new(&mut n_rng, first_oct, amps)),
            );
        }

        let continents = DensityFunction::Noise {
            noise_id: "minecraft:continentalness".to_string(),
            noise: None,
            xz_scale: 0.25,
            y_scale: 0.0,
            shift_x: None,
            shift_z: None,
        };
        let y_grad = DensityFunction::Gradient {
            axis: Axis::Y,
            from_coordinate: -64,
            to_coordinate: 320,
            from_value: 1.5,
            to_value: -1.5,
        };
        let mut final_density = DensityFunction::Binary {
            op: BinaryOp::Add,
            arg1: Box::new(y_grad),
            arg2: Box::new(continents.clone()),
        };

        let mut climate = ClimateSampler {
            temperature: DensityFunction::Noise {
                noise_id: "minecraft:temperature".to_string(),
                noise: None,
                xz_scale: 0.25,
                y_scale: 0.0,
                shift_x: None,
                shift_z: None,
            },
            humidity: DensityFunction::Noise {
                noise_id: "minecraft:vegetation".to_string(),
                noise: None,
                xz_scale: 0.25,
                y_scale: 0.0,
                shift_x: None,
                shift_z: None,
            },
            continentalness: continents,
            erosion: DensityFunction::Noise {
                noise_id: "minecraft:erosion".to_string(),
                noise: None,
                xz_scale: 0.25,
                y_scale: 0.0,
                shift_x: None,
                shift_z: None,
            },
            depth: DensityFunction::Gradient {
                axis: Axis::Y,
                from_coordinate: -64,
                to_coordinate: 320,
                from_value: 1.5,
                to_value: -1.5,
            },
            weirdness: DensityFunction::Noise {
                noise_id: "minecraft:ridge".to_string(),
                noise: None,
                xz_scale: 0.25,
                y_scale: 0.0,
                shift_x: None,
                shift_z: None,
            },
        };
        final_density.bind_noises(&noises);
        climate.bind_noises(&noises);

        Self {
            seed,
            noises,
            cache_count: 0,
            settings: NoiseGeneratorSettings {
                dimension: DimensionKind::Overworld,
                min_y: -64,
                height: 384,
                gen_height: 384,
                sea_level: 63,
                cell_w: 4,
                cell_h: 8,
                final_density,
                aquifer: None,
                carvers: Vec::new(),
                material: None,
                preliminary_surface: None,
                ore_veins: Vec::new(),
                climate,
                biome_source,
                end_biomes: None,
                surface_biomes: SurfaceBiomeIds::default(),
                palette,
            },
        }
    }

    /// Creates a fallback Nether-like generator when vanilla JSON is unavailable.
    pub fn nether(seed: u64, palette: TerrainPalette, biome_source: MultiNoiseBiomeSource) -> Self {
        let mut rng = XoroshiroRandom::from_seed(seed);
        let mut noises = NoiseMap::new();
        for (name, oct) in [
            ("minecraft:nether/base_3d_noise", -7),
            ("minecraft:nether/temperature", -7),
            ("minecraft:nether/vegetation", -7),
        ] {
            let mut n_rng = rng.fork();
            noises.insert(
                name.to_string(),
                Arc::new(NormalNoise::new(&mut n_rng, oct, &[1.0, 1.0, 0.5])),
            );
        }
        let ceiling = DensityFunction::Gradient {
            axis: Axis::Y,
            from_coordinate: 104,
            to_coordinate: 128,
            from_value: 1.0,
            to_value: 0.0,
        };
        let floor = DensityFunction::Gradient {
            axis: Axis::Y,
            from_coordinate: -8,
            to_coordinate: 24,
            from_value: 0.0,
            to_value: 1.0,
        };
        let mut final_density = DensityFunction::Lerp {
            alpha: Box::new(floor),
            first: Box::new(DensityFunction::Constant(2.5)),
            second: Box::new(DensityFunction::Lerp {
                alpha: Box::new(ceiling),
                first: Box::new(DensityFunction::Constant(0.9375)),
                second: Box::new(DensityFunction::Noise {
                    noise_id: "minecraft:nether/base_3d_noise".to_string(),
                    noise: None,
                    xz_scale: 0.25,
                    y_scale: 0.25,
                    shift_x: None,
                    shift_z: None,
                }),
            }),
        };
        let mut climate = ClimateSampler {
            temperature: DensityFunction::Noise {
                noise_id: "minecraft:nether/temperature".to_string(),
                noise: None,
                xz_scale: 0.25,
                y_scale: 0.0,
                shift_x: None,
                shift_z: None,
            },
            humidity: DensityFunction::Noise {
                noise_id: "minecraft:nether/vegetation".to_string(),
                noise: None,
                xz_scale: 0.25,
                y_scale: 0.0,
                shift_x: None,
                shift_z: None,
            },
            continentalness: DensityFunction::Constant(0.0),
            erosion: DensityFunction::Constant(0.0),
            depth: DensityFunction::Constant(0.0),
            weirdness: DensityFunction::Constant(0.0),
        };
        final_density.bind_noises(&noises);
        climate.bind_noises(&noises);
        Self {
            seed,
            noises,
            cache_count: 0,
            settings: NoiseGeneratorSettings {
                dimension: DimensionKind::Nether,
                min_y: 0,
                height: 256,
                gen_height: 128,
                sea_level: 32,
                cell_w: 4,
                cell_h: 8,
                final_density,
                aquifer: None,
                carvers: Vec::new(),
                material: None,
                preliminary_surface: None,
                ore_veins: Vec::new(),
                climate,
                biome_source,
                end_biomes: None,
                surface_biomes: SurfaceBiomeIds::default(),
                palette,
            },
        }
    }

    /// Creates a fallback End-like generator when vanilla JSON is unavailable.
    pub fn end(seed: u64, palette: TerrainPalette, end_biomes: EndBiomeSource) -> Self {
        let mut rng = XoroshiroRandom::from_seed(seed);
        let simplex = Arc::new(SimplexNoise::new(&mut rng));
        let islands = DensityFunction::EndOuterIslands(simplex);
        let y_grad = DensityFunction::Gradient {
            axis: Axis::Y,
            from_coordinate: 0,
            to_coordinate: 128,
            from_value: 0.6,
            to_value: -0.9,
        };
        let final_density = DensityFunction::Binary {
            op: BinaryOp::Add,
            arg1: Box::new(y_grad),
            arg2: Box::new(islands.clone()),
        };
        let climate = ClimateSampler {
            temperature: DensityFunction::Constant(0.0),
            humidity: DensityFunction::Constant(0.0),
            continentalness: DensityFunction::Constant(0.0),
            erosion: islands,
            depth: DensityFunction::Constant(0.0),
            weirdness: DensityFunction::Constant(0.0),
        };
        Self {
            seed,
            noises: NoiseMap::new(),
            cache_count: 0,
            settings: NoiseGeneratorSettings {
                dimension: DimensionKind::End,
                min_y: 0,
                height: 256,
                gen_height: 128,
                sea_level: 0,
                cell_w: 8,
                cell_h: 4,
                final_density,
                aquifer: None,
                carvers: Vec::new(),
                material: None,
                preliminary_surface: None,
                ore_veins: Vec::new(),
                climate,
                biome_source: MultiNoiseBiomeSource::new(Vec::new()),
                end_biomes: Some(end_biomes),
                surface_biomes: SurfaceBiomeIds::default(),
                palette,
            },
        }
    }

    #[inline]
    fn biome_from_sample(&self, wx: i32, wz: i32, target: [f32; 6]) -> u32 {
        if let Some(end_biomes) = &self.settings.end_biomes {
            // The end samples its height noise once per chunk, at the chunk's weird coordinates.
            let (sx, sz) = EndBiomeSource::erosion_sample_xz(wx, wz);
            let erosion = if end_biomes.is_central_island(wx, wz) {
                target[3]
            } else {
                self.settings
                    .climate
                    .erosion
                    .compute(FunctionContext::new(sx, 0, sz), &self.noises) as f32
            };
            end_biomes.find_biome(wx, wz, erosion)
        } else {
            self.settings.biome_source.find_biome(target)
        }
    }

    /// The raw climate target `[temperature, humidity, continentalness, erosion, depth, weirdness]`.
    pub fn climate_target(&self, wx: i32, wy: i32, wz: i32) -> [f32; 6] {
        with_eval_cache(self.cache_count, |cache| {
            self.settings.climate.sample_cached(
                FunctionContext::new(wx, wy, wz),
                &self.noises,
                cache,
            )
        })
    }

    /// Returns the biome registry ID at block coordinates `(wx, wy, wz)`.
    pub fn biome_id_at(&self, wx: i32, wy: i32, wz: i32) -> u32 {
        with_eval_cache(self.cache_count, |cache| {
            let target = self.settings.climate.sample_cached(
                FunctionContext::new(wx, wy, wz),
                &self.noises,
                cache,
            );
            self.biome_from_sample(wx, wz, target)
        })
    }

    /// Searches outward in 32-block steps up to `radius` for a biome matching `target_ids`.
    pub fn locate_biome(
        &self,
        target_ids: &[u32],
        origin_x: i32,
        origin_y: i32,
        origin_z: i32,
        radius: i32,
    ) -> Option<(i32, i32, i32)> {
        if target_ids.is_empty() {
            return None;
        }
        let step = 32;
        let max_ring = radius.max(0) / step;
        with_eval_cache(self.cache_count, |cache| {
            for ring in 0..=max_ring {
                for dz in -ring..=ring {
                    for dx in -ring..=ring {
                        if ring > 0 && dx.abs() != ring && dz.abs() != ring {
                            continue;
                        }
                        let wx = origin_x + dx * step;
                        let wz = origin_z + dz * step;
                        if (wx - origin_x).abs() > radius || (wz - origin_z).abs() > radius {
                            continue;
                        }
                        let target = self.settings.climate.sample_cached(
                            FunctionContext::new(wx, origin_y, wz),
                            &self.noises,
                            cache,
                        );
                        let id = self.biome_from_sample(wx, wz, target);
                        if target_ids.contains(&id) {
                            return Some((wx, origin_y, wz));
                        }
                    }
                }
            }
            None
        })
    }

    /// Generates a full chunk at `(chunk_x, chunk_z)` using cell trilinear density interpolation.
    pub fn generate_chunk(&self, chunk_x: i32, chunk_z: i32, info: &impl BlockInfo) -> Chunk {
        thread_local! {
            static GEN_BLOCKS: std::cell::RefCell<Vec<u16>> = const { std::cell::RefCell::new(Vec::new()) };
        }
        let mut blocks = GEN_BLOCKS.with(|cell| std::mem::take(&mut *cell.borrow_mut()));
        let (mut chunk, active_sections) =
            self.generate_chunk_into_u16(chunk_x, chunk_z, &mut blocks);
        for sy in 0..active_sections {
            let _ =
                chunk.sections_mut()[sy].set_blocks_u16(&blocks[sy * 4096..(sy + 1) * 4096], info);
        }
        chunk.compute_heightmaps_from_u16(&blocks[..active_sections * 4096], info);
        GEN_BLOCKS.with(|cell| {
            *cell.borrow_mut() = blocks;
        });
        chunk
    }

    /// Populates biomes on a fresh [`Chunk`] and writes raw terrain + surface block state IDs into
    /// `blocks` (`blocks[y_idx * 256 + lz * 16 + lx]`) without packing block sections or computing
    /// heightmaps yet. Returns `(chunk, active_sections)`.
    pub fn generate_chunk_into_u16(
        &self,
        chunk_x: i32,
        chunk_z: i32,
        blocks: &mut Vec<u16>,
    ) -> (Chunk, usize) {
        self.generate_chunk_into_u16_with(chunk_x, chunk_z, blocks, None, false)
    }

    /// Fast path for `ChunkGenerator.getBaseHeight` (`WORLD_SURFACE_WG` and `OCEAN_FLOOR_WG`):
    /// evaluates only the uncarved 3D noise + aquifer terrain (skipping biomes, surface material
    /// rules, ore veins, carvers, and `Chunk` allocation).
    pub fn generate_base_heights(&self, chunk_x: i32, chunk_z: i32) -> (i32, Vec<[i16; 2]>) {
        thread_local! {
            static HEIGHT_BLOCKS: std::cell::RefCell<Vec<u16>> =
                const { std::cell::RefCell::new(Vec::new()) };
        }
        let min_y = self.settings.min_y;
        let chunk_height = self.settings.height;
        let gen_height = self.settings.gen_height.min(chunk_height) as usize;
        let (air, water) = (self.settings.palette.air, self.settings.palette.water);
        let mut raw = HEIGHT_BLOCKS.with(|cell| std::mem::take(&mut *cell.borrow_mut()));
        let mut eval_cache = take_eval_cache(self.cache_count);
        let _ = self.fill_base_terrain(chunk_x, chunk_z, &mut raw, None, &mut eval_cache);
        let mut columns = vec![[0_i16; 2]; 256];
        for y_idx in (0..gen_height).rev() {
            let row = &raw[y_idx * 256..(y_idx + 1) * 256];
            for (column, &block) in columns.iter_mut().zip(row) {
                if column[0] == 0 && block != air {
                    column[0] = y_idx as i16 + 1;
                }
                if column[1] == 0 && block != air && block != water {
                    column[1] = y_idx as i16 + 1;
                }
            }
        }
        HEIGHT_BLOCKS.with(|cell| {
            let mut slot = cell.borrow_mut();
            if raw.capacity() > slot.capacity() {
                *slot = raw;
            }
        });
        (min_y, columns)
    }

    /// [`Self::generate_chunk_into_u16`] with the terrain adaptation of nearby structures (the
    /// beardifier is added to the final density of every block, outside `interpolated`) and,
    /// when `carve` is set, the caves and ravines. The plain variant stays carver-free because
    /// vanilla's base height queries use the uncarved noise column.
    pub fn generate_chunk_into_u16_with(
        &self,
        chunk_x: i32,
        chunk_z: i32,
        blocks: &mut Vec<u16>,
        beardifier: Option<&crate::beardifier::Beardifier>,
        carve: bool,
    ) -> (Chunk, usize) {
        let min_y = self.settings.min_y;
        let chunk_height = self.settings.height;
        let gen_height = self.settings.gen_height.min(chunk_height);
        let pal = self.settings.palette;
        let sea_level = self.settings.sea_level;
        let dim = self.settings.dimension;
        let base_x = chunk_x * 16;
        let base_z = chunk_z * 16;
        let mut eval_cache = take_eval_cache(self.cache_count);
        let (max_solid_y, mut aquifer, aquifer_skip_y) =
            self.fill_base_terrain(chunk_x, chunk_z, blocks, beardifier, &mut eval_cache);
        let chunk = Chunk::new(
            min_y,
            chunk_height as u32,
            self.settings.palette.air as u32,
            0,
            16,
            GENERATED_BIOME_BITS,
        )
        .expect("valid chunk dimensions");
        self.finish_chunk_surface_and_biomes(
            chunk_x,
            chunk_z,
            base_x,
            base_z,
            min_y,
            chunk_height,
            gen_height,
            pal,
            sea_level,
            dim,
            carve,
            &max_solid_y,
            &mut aquifer,
            aquifer_skip_y,
            blocks,
            chunk,
        )
    }

    fn fill_base_terrain<'a>(
        &'a self,
        chunk_x: i32,
        chunk_z: i32,
        blocks: &mut Vec<u16>,
        beardifier: Option<&crate::beardifier::Beardifier>,
        eval_cache: &'a mut EvalCache,
    ) -> ([i32; 256], Option<Aquifer<'a>>, i32) {
        let beardifier = beardifier.filter(|b| !b.is_empty());
        let min_y = self.settings.min_y;
        let chunk_height = self.settings.height;
        let gen_height = self.settings.gen_height.min(chunk_height);

        let cell_w = self.settings.cell_w.max(1);
        let cell_h = self.settings.cell_h.max(1);
        let cells_x = 16 / cell_w + 1;
        let cells_z = 16 / cell_w + 1;
        let cells_y = (gen_height as usize) / cell_h + 1;

        let base_x = chunk_x * 16;
        let base_z = chunk_z * 16;

        // Pre-warm all 2D `Cached` nodes in post-order across the `5x5` cell corners via batched
        // SIMD noise evaluation so subsequent vertical Y loops hit `slots_2d` with zero misses.
        let prewarm_timer = crate::stage::enter(crate::stage::Stage::Prewarm2d);
        if cells_x * cells_z <= 32 {
            let mut wx_arr = [0i32; 32];
            let mut wz_arr = [0i32; 32];
            let mut k = 0usize;
            for cz in 0..cells_z {
                let wz = base_z + (cz * cell_w) as i32;
                for cx in 0..cells_x {
                    wx_arr[k] = base_x + (cx * cell_w) as i32;
                    wz_arr[k] = wz;
                    k += 1;
                }
            }
            self.settings.final_density.prewarm_2d_caches(
                &wx_arr[..k],
                &wz_arr[..k],
                &self.noises,
                eval_cache,
            );
        }
        drop(prewarm_timer);
        let corners_timer = crate::stage::enter(crate::stage::Stage::Corners);

        // Sample density at cell corners (column-major so 2D caches stay hot across all Y).
        thread_local! {
            static GEN_CORNERS: std::cell::RefCell<Vec<f64>> = const { std::cell::RefCell::new(Vec::new()) };
        }
        let corner_count = cells_x * cells_y * cells_z;
        let mut corners = GEN_CORNERS.with(|cell| std::mem::take(&mut *cell.borrow_mut()));
        corners.clear();
        corners.resize(corner_count, 0.0);
        let idx = |cx: usize, cy: usize, cz: usize| (cy * cells_z + cz) * cells_x + cx;
        // Vanilla interpolates the `interpolated` input and evaluates the rest per block in f32.
        let exact_inner = self
            .settings
            .final_density
            .sole_interpolated()
            .filter(|_| self.settings.final_density.eval_outer_f32(0.0) == 0.0);

        // `min(squeeze(interpolated(..)), other)`: the first operand is interpolated exactly, the
        // second one is sampled at the corners that matter and interpolated alongside it.
        let min_exact =
            self.settings
                .final_density
                .as_top_level_min()
                .filter(|(primary, secondary)| {
                    !secondary.has_cached_nodes()
                        && primary.sole_interpolated().is_some()
                        && primary.eval_outer_f32(0.0) == 0.0
                });
        thread_local! {
            static GEN_INNER_C: std::cell::RefCell<Vec<f32>> = const { std::cell::RefCell::new(Vec::new()) };
            static GEN_SEC_C: std::cell::RefCell<Vec<f32>> = const { std::cell::RefCell::new(Vec::new()) };
            static GEN_SEC_INPUTS: std::cell::RefCell<Vec<Vec<f32>>> = const { std::cell::RefCell::new(Vec::new()) };
        }
        let mut inner_c = GEN_INNER_C.with(|cell| std::mem::take(&mut *cell.borrow_mut()));
        let mut sec_c = GEN_SEC_C.with(|cell| std::mem::take(&mut *cell.borrow_mut()));
        // The second operand (noodle caves) holds its own `interpolated` nodes: vanilla
        // interpolates each of them and evaluates the expression around them per block.
        let mut sec_nodes: Vec<&DensityFunction> = Vec::new();
        let sec_pure = min_exact.is_some()
            && self
                .settings
                .final_density
                .as_top_level_min()
                .is_some_and(|(_, secondary)| secondary.pure_outer_interpolated(&mut sec_nodes))
            && !sec_nodes.is_empty()
            && sec_nodes.len() <= 8;
        let mut sec_inputs = GEN_SEC_INPUTS.with(|cell| std::mem::take(&mut *cell.borrow_mut()));
        thread_local! {
            static SEC_PROG_CACHE: std::cell::RefCell<(usize, Option<crate::density::OuterProgram>)> = const { std::cell::RefCell::new((0, None)) };
        }
        let sec_prog = if sec_pure {
            min_exact.and_then(|(_, secondary)| {
                let key = std::ptr::from_ref(secondary) as usize;
                SEC_PROG_CACHE.with(|cell| {
                    let mut cache = cell.borrow_mut();
                    if cache.0 != key {
                        cache.0 = key;
                        cache.1 = crate::density::OuterProgram::compile(secondary);
                    }
                    cache.1.clone()
                })
            })
        } else {
            None
        };
        if min_exact.is_some() {
            inner_c.clear();
            inner_c.resize(corner_count, 0.0);
            if sec_pure {
                sec_inputs.resize_with(sec_nodes.len(), Vec::new);
                for buf in &mut sec_inputs[..sec_nodes.len()] {
                    buf.clear();
                    buf.resize(corner_count, 0.0);
                }
            } else {
                sec_c.clear();
                sec_c.resize(corner_count, 1.0e9);
            }
        }

        if let Some((primary, secondary)) = self.settings.final_density.as_top_level_min()
            && !secondary.has_cached_nodes()
            && exact_inner.is_none()
        {
            let mut y_has_pos = [false; 128];
            let mut y_has_pos_heap = if cells_y > 128 {
                vec![false; cells_y]
            } else {
                Vec::new()
            };
            let y_flags: &mut [bool] = if cells_y <= 128 {
                &mut y_has_pos[..cells_y]
            } else {
                &mut y_has_pos_heap
            };
            for cz in 0..cells_z {
                let wz = base_z + (cz * cell_w) as i32;
                for cx in 0..cells_x {
                    let wx = base_x + (cx * cell_w) as i32;
                    for cy in 0..cells_y {
                        let wy = min_y + (cy * cell_h) as i32;
                        let val = if let Some(inner) = primary.sole_interpolated()
                            && min_exact.is_some()
                        {
                            let v = inner.compute_cached_clamped(
                                FunctionContext::new(wx, wy, wz),
                                &self.noises,
                                eval_cache,
                                f64::NEG_INFINITY,
                                f64::INFINITY,
                            ) as f32;
                            inner_c[idx(cx, cy, cz)] = v;
                            f64::from(primary.eval_outer_f32(v))
                        } else {
                            primary.compute_cached_clamped(
                                FunctionContext::new(wx, wy, wz),
                                &self.noises,
                                eval_cache,
                                f64::NEG_INFINITY,
                                f64::INFINITY,
                            )
                        };
                        corners[idx(cx, cy, cz)] = val;
                        if val > 0.0 {
                            y_flags[cy] = true;
                        }
                    }
                }
            }
            for cz in 0..cells_z {
                let wz = base_z + (cz * cell_w) as i32;
                let z0 = cz.saturating_sub(1);
                let z1 = (cz + 1).min(cells_z - 1);
                for cx in 0..cells_x {
                    let wx = base_x + (cx * cell_w) as i32;
                    let x0 = cx.saturating_sub(1);
                    let x1 = (cx + 1).min(cells_x - 1);
                    for cy in 0..cells_y {
                        let y0 = cy.saturating_sub(1);
                        let y1 = (cy + 1).min(cells_y - 1);
                        if !y_flags[y0..=y1].iter().any(|&p| p) {
                            continue;
                        }
                        let i = idx(cx, cy, cz);
                        let mut near_pos = corners[i] > 0.0;
                        if !near_pos {
                            'nbr: for ny in y0..=y1 {
                                if !y_flags[ny] {
                                    continue;
                                }
                                for nz in z0..=z1 {
                                    for nx in x0..=x1 {
                                        if corners[idx(nx, ny, nz)] > 0.0 {
                                            near_pos = true;
                                            break 'nbr;
                                        }
                                    }
                                }
                            }
                        }
                        if near_pos {
                            let wy = min_y + (cy * cell_h) as i32;
                            let ctx = FunctionContext::new(wx, wy, wz);
                            let s = if sec_pure {
                                // Evaluate each `interpolated` cave/noodle node once and derive
                                // `s` via `eval_outer_multi_f32` instead of computing them twice.
                                let mut vals = [0.0f32; 8];
                                let n = sec_nodes.len();
                                if n <= vals.len() {
                                    for (k, (node, values)) in
                                        sec_nodes.iter().zip(&mut sec_inputs).enumerate()
                                    {
                                        let v = node.compute(ctx, &self.noises) as f32;
                                        values[i] = v;
                                        vals[k] = v;
                                    }
                                    f64::from(secondary.eval_outer_multi_f32(&vals[..n], 0))
                                } else {
                                    let mut dyn_vals = Vec::with_capacity(n);
                                    for (node, values) in sec_nodes.iter().zip(&mut sec_inputs) {
                                        let v = node.compute(ctx, &self.noises) as f32;
                                        values[i] = v;
                                        dyn_vals.push(v);
                                    }
                                    f64::from(secondary.eval_outer_multi_f32(&dyn_vals, 0))
                                }
                            } else {
                                let s = secondary.compute(ctx, &self.noises);
                                if min_exact.is_some() {
                                    sec_c[i] = s as f32;
                                }
                                s
                            };
                            if s < corners[i] {
                                corners[i] = s;
                            }
                        }
                    }
                }
            }
        } else {
            for cz in 0..cells_z {
                let wz = base_z + (cz * cell_w) as i32;
                for cx in 0..cells_x {
                    let wx = base_x + (cx * cell_w) as i32;
                    for cy in 0..cells_y {
                        let wy = min_y + (cy * cell_h) as i32;
                        corners[idx(cx, cy, cz)] = exact_inner
                            .unwrap_or(&self.settings.final_density)
                            .compute_cached_clamped(
                                FunctionContext::new(wx, wy, wz),
                                &self.noises,
                                eval_cache,
                                f64::NEG_INFINITY,
                                f64::INFINITY,
                            );
                    }
                }
            }
        }

        drop(corners_timer);
        let _cell_fill_timer = crate::stage::enter(crate::stage::Stage::CellFill);
        let pal = self.settings.palette;
        let sea_level = self.settings.sea_level;
        let dim = self.settings.dimension;
        let top_gen_y = min_y + gen_height - 1;
        let mut max_solid_y = [min_y; 256];
        let total_blocks = (chunk_height as usize) * 256;
        blocks.clear();
        blocks.resize(total_blocks, pal.air);

        // Vanilla's aquifer decides the fluid of every non-solid block (overworld only).
        let mut aquifer = if dim == DimensionKind::Overworld {
            self.settings.aquifer.as_deref().map(move |config| {
                Aquifer::new(
                    config,
                    &self.noises,
                    eval_cache,
                    [base_x, min_y, base_z],
                    [base_x + 15, min_y + gen_height - 1, base_z + 15],
                )
            })
        } else {
            None
        };
        let aquifer_skip_y = aquifer
            .as_ref()
            .map_or(i32::MIN, |a| a.skip_sampling_above_y);
        // The bedrock floor (and the nether's roof) are `vertical_gradient` surface rules.
        let bedrock_floor = (dim != DimensionKind::End).then(|| {
            GradientRandom::new(
                self.seed,
                dim == DimensionKind::Nether,
                "minecraft:bedrock_floor",
            )
        });
        let bedrock_roof = (dim == DimensionKind::Nether)
            .then(|| GradientRandom::new(self.seed, true, "minecraft:bedrock_roof"));
        let material_bedrock = self.settings.material.is_some();
        let is_bedrock = |wx: i32, wy: i32, wz: i32| -> bool {
            if material_bedrock {
                return false;
            }
            if wy < min_y + 5
                && bedrock_floor
                    .as_ref()
                    .is_some_and(|r| r.test(wx, wy, wz, min_y, min_y + 5))
            {
                return true;
            }
            wy >= top_gen_y - 5
                && bedrock_roof
                    .as_ref()
                    .is_some_and(|r| !r.test(wx, wy, wz, top_gen_y - 5, top_gen_y))
        };

        // Trilinearly interpolate within each cell and place base blocks (heightmaps updated once at end).
        for cy in 0..(cells_y - 1) {
            let cell_wy_base = min_y + (cy * cell_h) as i32;
            let cell_wy_end = cell_wy_base + cell_h as i32;
            for cz in 0..(cells_z - 1) {
                for cx in 0..(cells_x - 1) {
                    let c000 = corners[idx(cx, cy, cz)];
                    let c100 = corners[idx(cx + 1, cy, cz)];
                    let c010 = corners[idx(cx, cy + 1, cz)];
                    let c110 = corners[idx(cx + 1, cy + 1, cz)];
                    let c001 = corners[idx(cx, cy, cz + 1)];
                    let c101 = corners[idx(cx + 1, cy, cz + 1)];
                    let c011 = corners[idx(cx, cy + 1, cz + 1)];
                    let c111 = corners[idx(cx + 1, cy + 1, cz + 1)];

                    // The beardifier is added per block, so its cells cannot use the corner shortcuts.
                    let near_beard = beardifier.is_some_and(|b| {
                        b.affects_box(
                            [
                                base_x + (cx * cell_w) as i32,
                                cell_wy_base,
                                base_z + (cz * cell_w) as i32,
                            ],
                            [
                                base_x + ((cx + 1) * cell_w) as i32,
                                cell_wy_end,
                                base_z + ((cz + 1) * cell_w) as i32,
                            ],
                        )
                    });
                    // Fast skip: if all 8 corners are <= 0 above sea level (and in End or Overworld), the cell is air.
                    let all_non_pos = !near_beard
                        && c000 <= 0.0
                        && c100 <= 0.0
                        && c010 <= 0.0
                        && c110 <= 0.0
                        && c001 <= 0.0
                        && c101 <= 0.0
                        && c011 <= 0.0
                        && c111 <= 0.0;
                    if all_non_pos
                        && ((dim != DimensionKind::Nether
                            && cell_wy_base >= sea_level
                            && cell_wy_base > aquifer_skip_y)
                            || (dim == DimensionKind::Nether
                                && cell_wy_base > sea_level
                                && cell_wy_end <= top_gen_y))
                    {
                        continue;
                    }
                    // Fast fill: all-water cell below sea level in Overworld without trilinear math.
                    if dim == DimensionKind::Overworld
                        && all_non_pos
                        && cell_wy_base > min_y
                        && cell_wy_end <= sea_level
                        && cell_wy_base > aquifer_skip_y
                    {
                        for dy in 0..cell_h {
                            let y_off = ((cell_wy_base + dy as i32 - min_y) as usize) * 256;
                            for dz in 0..cell_w {
                                let row = y_off + (cz * cell_w + dz) * 16 + cx * cell_w;
                                blocks[row..row + cell_w].fill(pal.water);
                            }
                        }
                        continue;
                    }
                    // Fast fill: all-solid underground/interior cell with uniform material.
                    let all_pos = !near_beard
                        && c000 > 0.0
                        && c100 > 0.0
                        && c010 > 0.0
                        && c110 > 0.0
                        && c001 > 0.0
                        && c101 > 0.0
                        && c011 > 0.0
                        && c111 > 0.0;
                    if all_pos {
                        let solid_state = match dim {
                            DimensionKind::Overworld
                                if cell_wy_base > min_y && cell_wy_end <= 0 =>
                            {
                                Some(pal.deepslate)
                            }
                            DimensionKind::Overworld
                                if cell_wy_base > min_y && cell_wy_base >= 0 =>
                            {
                                Some(pal.stone)
                            }
                            DimensionKind::Nether
                                if cell_wy_base > min_y && cell_wy_end <= top_gen_y =>
                            {
                                Some(pal.netherrack)
                            }
                            DimensionKind::End => Some(pal.end_stone),
                            _ => None,
                        };
                        if let Some(fill_state) = solid_state {
                            for dy in 0..cell_h {
                                let y_off = ((cell_wy_base + dy as i32 - min_y) as usize) * 256;
                                for dz in 0..cell_w {
                                    let row = y_off + (cz * cell_w + dz) * 16 + cx * cell_w;
                                    blocks[row..row + cell_w].fill(fill_state);
                                }
                            }
                            if dim == DimensionKind::Overworld {
                                let top_y = cell_wy_end - 1;
                                for dz in 0..cell_w {
                                    let lz = cz * cell_w + dz;
                                    for dx in 0..cell_w {
                                        let col = lz * 16 + cx * cell_w + dx;
                                        if top_y > max_solid_y[col] {
                                            max_solid_y[col] = top_y;
                                        }
                                    }
                                }
                            }
                            continue;
                        }
                    }

                    // Vanilla's float cell interpolation (`InterpolatedFunction.fillCell`): lerp along z,
                    // then x, then step the remaining y gradient with `value += valueStep`.
                    let fill = |out: &mut [f32; 512], v: [f32; 8]| {
                        let lerp = |a: f32, p0: f32, p1: f32| p0 + a * (p1 - p0);
                        let inv_xz = 1.0f32 / cell_w as f32;
                        let inv_y = 1.0f32 / cell_h as f32;
                        let [v000, v100, v010, v110, v001, v101, v011, v111] = v;
                        for dz in 0..cell_w {
                            let az = dz as f32 * inv_xz;
                            let v00 = lerp(az, v000, v001);
                            let v01 = lerp(az, v010, v011);
                            let v10 = lerp(az, v100, v101);
                            let v11 = lerp(az, v110, v111);
                            for dx in 0..cell_w {
                                let ax = dx as f32 * inv_xz;
                                let v_0 = lerp(ax, v00, v10);
                                let v_1 = lerp(ax, v01, v11);
                                let step = (v_1 - v_0) * inv_y;
                                let mut value = v_0;
                                for dy in 0..cell_h {
                                    out[(dy * cell_w + dz) * cell_w + dx] = value;
                                    value += step;
                                }
                            }
                        }
                    };
                    let mut cell_dens = [0.0f32; 512];
                    let mut cell_sec = [0.0f32; 512];
                    let mut cell_nodes = [[0.0f32; 512]; 8];
                    if min_exact.is_some() {
                        let g = |dx: usize, dy: usize, dz: usize, a: &[f32]| {
                            a[idx(cx + dx, cy + dy, cz + dz)]
                        };
                        let pick = |a: &[f32]| {
                            [
                                g(0, 0, 0, a),
                                g(1, 0, 0, a),
                                g(0, 1, 0, a),
                                g(1, 1, 0, a),
                                g(0, 0, 1, a),
                                g(1, 0, 1, a),
                                g(0, 1, 1, a),
                                g(1, 1, 1, a),
                            ]
                        };
                        fill(&mut cell_dens, pick(&inner_c));
                        if sec_pure {
                            for (cell, values) in cell_nodes.iter_mut().zip(&sec_inputs) {
                                fill(cell, pick(values));
                            }
                        } else {
                            fill(&mut cell_sec, pick(&sec_c));
                        }
                    } else {
                        fill(
                            &mut cell_dens,
                            [
                                c000 as f32,
                                c100 as f32,
                                c010 as f32,
                                c110 as f32,
                                c001 as f32,
                                c101 as f32,
                                c011 as f32,
                                c111 as f32,
                            ],
                        );
                    }
                    for dy in 0..cell_h {
                        let wy = cell_wy_base + dy as i32;
                        let y_off = ((wy - min_y) as usize) * 256;
                        for dz in 0..cell_w {
                            let lz = cz * cell_w + dz;
                            let z_off = y_off + lz * 16;
                            for dx in 0..cell_w {
                                let lx = cx * cell_w + dx;
                                let interpolated = cell_dens[(dy * cell_w + dz) * cell_w + dx];
                                let density = if let Some((primary, secondary)) = min_exact {
                                    let i = (dy * cell_w + dz) * cell_w + dx;
                                    let other = if sec_pure {
                                        let mut vals = [0.0f32; 8];
                                        for (v, cell) in vals.iter_mut().zip(&cell_nodes) {
                                            *v = cell[i];
                                        }
                                        if let Some(prog) = &sec_prog {
                                            prog.eval(&vals)
                                        } else {
                                            secondary.eval_outer_multi_f32(&vals, 0)
                                        }
                                    } else {
                                        cell_sec[i]
                                    };
                                    f64::from(primary.eval_outer_f32(interpolated).min(other))
                                } else if exact_inner.is_some() {
                                    f64::from(
                                        self.settings.final_density.eval_outer_f32(interpolated),
                                    )
                                } else {
                                    f64::from(interpolated)
                                };

                                let density = match beardifier {
                                    Some(b) => f64::from(
                                        density as f32
                                            + b.sample(base_x + lx as i32, wy, base_z + lz as i32),
                                    ),
                                    None => density,
                                };
                                let state = match dim {
                                    DimensionKind::Overworld => {
                                        let is_bedrock = density > 0.0
                                            && is_bedrock(
                                                base_x + lx as i32,
                                                wy,
                                                base_z + lz as i32,
                                            );
                                        if is_bedrock {
                                            pal.bedrock
                                        } else if density > 0.0 {
                                            if wy < 0 { pal.deepslate } else { pal.stone }
                                        } else if let Some(aq) = aquifer.as_mut() {
                                            let substance = if wy > aquifer_skip_y {
                                                Some(aq.global_fluid_at(wy))
                                            } else {
                                                aq.compute_substance(
                                                    base_x + lx as i32,
                                                    wy,
                                                    base_z + lz as i32,
                                                    density,
                                                )
                                            };
                                            match substance {
                                                None if wy < 0 => pal.deepslate,
                                                None => pal.stone,
                                                Some(Fluid::Water) => pal.water,
                                                Some(Fluid::Lava) => pal.lava,
                                                Some(Fluid::Air) => pal.air,
                                            }
                                        } else if wy < sea_level {
                                            pal.water
                                        } else {
                                            pal.air
                                        }
                                    }
                                    DimensionKind::Nether => {
                                        if density > 0.0
                                            && is_bedrock(
                                                base_x + lx as i32,
                                                wy,
                                                base_z + lz as i32,
                                            )
                                        {
                                            pal.bedrock
                                        } else if density > 0.0 {
                                            pal.netherrack
                                        } else if wy < sea_level {
                                            pal.lava
                                        } else {
                                            pal.air
                                        }
                                    }
                                    DimensionKind::End => {
                                        if density > 0.0 {
                                            pal.end_stone
                                        } else {
                                            pal.air
                                        }
                                    }
                                };

                                if state != pal.air {
                                    blocks[z_off + lx] = state;
                                    if dim == DimensionKind::Overworld && state != pal.water {
                                        let col = lz * 16 + lx;
                                        if wy > max_solid_y[col] {
                                            max_solid_y[col] = wy;
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        GEN_CORNERS.with(|cell| {
            let mut slot = cell.borrow_mut();
            if corners.capacity() > slot.capacity() {
                *slot = corners;
            }
        });
        GEN_INNER_C.with(|cell| {
            let mut slot = cell.borrow_mut();
            if inner_c.capacity() > slot.capacity() {
                *slot = inner_c;
            }
        });
        GEN_SEC_C.with(|cell| {
            let mut slot = cell.borrow_mut();
            if sec_c.capacity() > slot.capacity() {
                *slot = sec_c;
            }
        });
        GEN_SEC_INPUTS.with(|cell| {
            let mut slot = cell.borrow_mut();
            if sec_inputs.capacity() >= slot.capacity() {
                *slot = sec_inputs;
            }
        });

        // Underground noise caves below solid terrain must stay air (or deep lava at y <= -55),
        // never flooded to sea level like open ocean/river basins. Iterate in [y][z][x] memory
        // order so each Y-slice is a contiguous 256-entry L1-cache scan.
        if dim == DimensionKind::Overworld && self.settings.aquifer.is_none() {
            let lava_or_air = |wy: i32| {
                if wy <= -55 && pal.lava != 0 {
                    pal.lava
                } else {
                    pal.air
                }
            };
            let cap_hi = sea_level.min(min_y + chunk_height);
            for wy in (min_y + 1)..cap_hi {
                let row_off = ((wy - min_y) as usize) * 256;
                let row = &mut blocks[row_off..row_off + 256];
                let replacement = lava_or_air(wy);
                for (cell, &top_y) in row.iter_mut().zip(max_solid_y.iter()) {
                    if *cell == pal.water && wy < top_y {
                        *cell = replacement;
                    }
                }
            }
        }

        (max_solid_y, aquifer, aquifer_skip_y)
    }

    #[allow(clippy::too_many_arguments)]
    fn finish_chunk_surface_and_biomes(
        &self,
        chunk_x: i32,
        chunk_z: i32,
        base_x: i32,
        base_z: i32,
        min_y: i32,
        chunk_height: i32,
        gen_height: i32,
        pal: TerrainPalette,
        sea_level: i32,
        dim: DimensionKind,
        carve: bool,
        max_solid_y: &[i32; 256],
        aquifer: &mut Option<Aquifer<'_>>,
        aquifer_skip_y: i32,
        blocks: &mut [u16],
        mut chunk: Chunk,
    ) -> (Chunk, usize) {
        let _ = (sea_level, max_solid_y);
        let top_gen_y = min_y + gen_height - 1;
        // The aquifer keeps the terrain cache borrowed until the carvers are done.
        let mut surface_cache = take_eval_cache(self.cache_count);
        let biomes_timer = crate::stage::enter(crate::stage::Stage::Biomes);
        // Populate 4x4x4 biome cells (fast 2D path when climate does not depend on Y) and
        // capture 4x4 surface biome ids for biome-aware surface material placement.
        let sections = (chunk_height as usize) / 16;
        let climate_varies_y = self.settings.climate.depends_on_y();
        let mut surface_biomes_4x4 = [0u32; 16];
        thread_local! {
            static GEN_BIOMES: std::cell::RefCell<Vec<[u32; 64]>> =
                const { std::cell::RefCell::new(Vec::new()) };
        }
        let mut section_biomes = GEN_BIOMES.with(|cell| std::mem::take(&mut *cell.borrow_mut()));
        section_biomes.clear();
        section_biomes.resize(sections, [0u32; 64]);

        if !climate_varies_y {
            let mut xs = [0i32; 16];
            let mut zs = [0i32; 16];
            for bz in 0..4 {
                for bx in 0..4 {
                    let i = bz * 4 + bx;
                    xs[i] = base_x + (bx * 4) as i32;
                    zs[i] = base_z + (bz * 4) as i32;
                }
            }
            let targets = self.settings.climate.sample_batch_2d_cached_16(
                &xs,
                min_y + 64,
                &zs,
                &self.noises,
                &mut surface_cache,
                true,
            );
            let mut surf_sec = [0u32; 64];
            for i in 0..16 {
                let biome_id = self.biome_from_sample(xs[i], zs[i], targets[i]);
                surface_biomes_4x4[i] = biome_id;
                let bz = i >> 2;
                let bx = i & 3;
                for by in 0..4 {
                    surf_sec[(by * 4 + bz) * 4 + bx] = biome_id;
                }
            }
            section_biomes.fill(surf_sec);
        } else if !self.settings.climate.horizontal_channels_depend_on_y() {
            let mut xs = [0i32; 16];
            let mut zs = [0i32; 16];
            for bz in 0..4 {
                for bx in 0..4 {
                    let i = bz * 4 + bx;
                    xs[i] = base_x + (bx * 4) as i32;
                    zs[i] = base_z + (bz * 4) as i32;
                }
            }
            let base_2ds = self.settings.climate.sample_batch_2d_cached_16(
                &xs,
                sea_level + 4,
                &zs,
                &self.noises,
                &mut surface_cache,
                false,
            );
            for bx in 0..4 {
                let wx = base_x + (bx * 4) as i32;
                for bz in 0..4 {
                    let wz = base_z + (bz * 4) as i32;
                    let base_2d = base_2ds[bz * 4 + bx];
                    let col_zero = if self.settings.end_biomes.is_none() {
                        self.settings
                            .biome_source
                            .find_zero_depth_column_biome(base_2d)
                    } else {
                        None
                    };
                    let surf_target = self.settings.climate.sample_depth_with_2d(
                        FunctionContext::new(wx, sea_level + 4, wz),
                        &self.noises,
                        &mut surface_cache,
                        base_2d,
                    );
                    let surf_biome = if let Some((zero_biome, zero_dist_sq)) = col_zero {
                        self.settings
                            .biome_source
                            .find_biome_with_column_zero_depth(
                                surf_target,
                                zero_biome,
                                zero_dist_sq,
                            )
                    } else {
                        self.biome_from_sample(wx, wz, surf_target)
                    };
                    surface_biomes_4x4[bz * 4 + bx] = surf_biome;
                    for (sy, sy_biomes) in section_biomes.iter_mut().enumerate() {
                        let wy = min_y + (sy * 16) as i32;
                        // In Overworld above sea level, depth <= 0 everywhere so the surface biome
                        // holds across all 4 vertical biome cells in the section without cave queries.
                        if dim == DimensionKind::Overworld && wy >= sea_level + 4 {
                            for by in 0..4 {
                                sy_biomes[(by * 4 + bz) * 4 + bx] = surf_biome;
                            }
                            continue;
                        }
                        for by in 0..4 {
                            let target = self.settings.climate.sample_depth_with_2d(
                                FunctionContext::new(wx, wy + (by * 4) as i32, wz),
                                &self.noises,
                                &mut surface_cache,
                                base_2d,
                            );
                            let biome_id = if let Some((zero_biome, zero_dist_sq)) = col_zero {
                                self.settings
                                    .biome_source
                                    .find_biome_with_column_zero_depth(
                                        target,
                                        zero_biome,
                                        zero_dist_sq,
                                    )
                            } else {
                                self.biome_from_sample(wx, wz, target)
                            };
                            sy_biomes[(by * 4 + bz) * 4 + bx] = biome_id;
                        }
                    }
                }
            }
        } else {
            for bz in 0..4 {
                let wz = base_z + (bz * 4) as i32;
                for bx in 0..4 {
                    let wx = base_x + (bx * 4) as i32;
                    let surf_target = self.settings.climate.sample_cached(
                        FunctionContext::new(wx, sea_level + 4, wz),
                        &self.noises,
                        &mut surface_cache,
                    );
                    surface_biomes_4x4[bz * 4 + bx] = self.biome_from_sample(wx, wz, surf_target);
                    for (sy, sy_biomes) in section_biomes.iter_mut().enumerate() {
                        let wy = min_y + (sy * 16) as i32;
                        for by in 0..4 {
                            let target = self.settings.climate.sample_cached(
                                FunctionContext::new(wx, wy + (by * 4) as i32, wz),
                                &self.noises,
                                &mut surface_cache,
                            );
                            let biome_id = self.biome_from_sample(wx, wz, target);
                            sy_biomes[(by * 4 + bz) * 4 + bx] = biome_id;
                        }
                    }
                }
            }
        }
        for sy in 0..section_biomes.len() {
            if sy > 0 && section_biomes[sy] == section_biomes[sy - 1] {
                let prev = chunk.sections()[sy - 1].biomes().clone();
                chunk.sections_mut()[sy].set_biomes_container(prev);
            } else {
                let _ = chunk.sections_mut()[sy].set_biomes_u32(&section_biomes[sy]);
            }
        }
        GEN_BIOMES.with(|cell| {
            *cell.borrow_mut() = section_biomes;
        });
        drop(biomes_timer);

        // Biome-aware top-down surface pass starting from each column's highest solid block.
        let sb = &self.settings.surface_biomes;
        let has_material = self.settings.material.is_some();
        if has_material {
            // The material rules replace the approximate passes below.
        } else if dim == DimensionKind::Overworld {
            let mut surface_materials_4x4 = [(pal.grass_block, pal.dirt, false); 16];
            for (i, &biome) in surface_biomes_4x4.iter().enumerate() {
                surface_materials_4x4[i] = if sb.badlands.contains(&biome) {
                    (
                        if pal.red_sand != 0 {
                            pal.red_sand
                        } else {
                            pal.sand
                        },
                        if pal.terracotta != 0 {
                            pal.terracotta
                        } else {
                            pal.dirt
                        },
                        true,
                    )
                } else if sb.sandy.contains(&biome) {
                    (pal.sand, pal.sand, false)
                } else if sb.snowy.contains(&biome) && pal.snow_block != 0 {
                    (pal.snow_block, pal.dirt, false)
                } else if sb.podzol.contains(&biome) && pal.podzol != 0 {
                    (pal.podzol, pal.dirt, false)
                } else if sb.mycelium.contains(&biome) && pal.mycelium != 0 {
                    (pal.mycelium, pal.dirt, false)
                } else {
                    (pal.grass_block, pal.dirt, false)
                };
            }
            for lz in 0..16 {
                for lx in 0..16 {
                    let top_y = max_solid_y[lz * 16 + lx];
                    if top_y <= min_y {
                        continue;
                    }
                    let (biome_top, biome_sub, is_badlands) =
                        surface_materials_4x4[(lz >> 2) * 4 + (lx >> 2)];

                    let mut depth_below_air = 0i32;
                    let col_off = lz * 16 + lx;
                    let mut in_air = top_y == min_y + gen_height - 1
                        || blocks[((top_y + 1 - min_y) as usize) * 256 + col_off] == pal.air;
                    for wy in (min_y + 1..=top_y).rev() {
                        let block_idx = ((wy - min_y) as usize) * 256 + col_off;
                        let current = blocks[block_idx];
                        if current == pal.air {
                            in_air = true;
                            depth_below_air = 0;
                        } else if current == pal.stone || current == pal.deepslate {
                            if in_air {
                                let top_block = if wy < sea_level {
                                    if is_badlands && pal.red_sand != 0 {
                                        pal.red_sand
                                    } else if wy <= sea_level - 4 {
                                        biome_sub
                                    } else {
                                        pal.sand
                                    }
                                } else if wy == sea_level && biome_top == pal.sand {
                                    pal.sand
                                } else if wy >= 120 {
                                    if biome_top == pal.snow_block {
                                        pal.snow_block
                                    } else {
                                        pal.stone
                                    }
                                } else {
                                    biome_top
                                };
                                blocks[block_idx] = top_block;
                                in_air = false;
                                depth_below_air = 1;
                            } else if depth_below_air < 4 && wy < 120 {
                                blocks[block_idx] = biome_sub;
                                depth_below_air += 1;
                            }
                        } else if current == pal.water {
                            in_air = false;
                        }
                    }
                }
            }
        } else if dim == DimensionKind::Nether && sb.has_nether() {
            let mut nether_top_4x4 = [0u16; 16];
            for (i, &biome) in surface_biomes_4x4.iter().enumerate() {
                nether_top_4x4[i] = if sb.crimson.contains(&biome) && pal.crimson_nylium != 0 {
                    pal.crimson_nylium
                } else if sb.warped.contains(&biome) && pal.warped_nylium != 0 {
                    pal.warped_nylium
                } else if sb.soul_sand.contains(&biome) && pal.soul_sand != 0 {
                    pal.soul_sand
                } else if sb.basalt.contains(&biome) && pal.basalt != 0 {
                    pal.basalt
                } else {
                    0
                };
            }
            for lz in 0..16 {
                for lx in 0..16 {
                    let top_block = nether_top_4x4[(lz >> 2) * 4 + (lx >> 2)];
                    if top_block == 0 {
                        continue;
                    }
                    let col_off = lz * 16 + lx;
                    for wy in (min_y + 1..top_gen_y - 1).rev() {
                        let block_idx = ((wy - min_y) as usize) * 256 + col_off;
                        let current = blocks[block_idx];
                        if current == pal.netherrack && blocks[block_idx + 256] == pal.air {
                            blocks[block_idx] = top_block;
                        }
                    }
                }
            }
        }

        // `MaterialSystem.buildSurface`: bedrock, surface layers and cave bands; it runs before the
        // carvers, exactly like vanilla's status order.
        let min_quart_y = min_y >> 2;
        let max_quart_y = ((min_y + chunk_height) >> 2) - 1;
        let quart_height = (max_quart_y - min_quart_y + 1).max(0) as usize;
        let mut surface_env = GenSurfaceEnv {
            generator: self,
            cache: &mut surface_cache,
            biomes_grid: vec![u32::MAX; quart_height * 36],
            columns_grid: [None; 36],
            biomes_extra: std::collections::HashMap::new(),
            columns_extra: std::collections::HashMap::new(),
            base_x,
            base_z,
            min_quart_x: (base_x - 2) >> 2,
            min_quart_z: (base_z - 2) >> 2,
            corners: None,
            min_quart_y,
            max_quart_y,
            veins: Default::default(),
            vein_gates: Vec::new(),
        };
        let material = self.settings.material.as_deref();
        let surface_timer = crate::stage::enter(crate::stage::Stage::SurfaceRules);
        let surface_heights = material.map(|material| {
            material.build_surface(
                &mut surface_env,
                &mut crate::material::ChunkColumns {
                    blocks: &mut blocks[..],
                    chunk_x,
                    chunk_z,
                    min_y,
                    height: chunk_height,
                    min_gen_y: min_y,
                    gen_depth: gen_height,
                },
            )
        });

        drop(surface_timer);
        let _carver_timer = crate::stage::enter(crate::stage::Stage::Carvers);
        // Carvers cut caves, rooms and ravines into the finished terrain; the aquifer (or the
        // dimension's global fluid) decides what fills each carved block.
        if carve && !self.settings.carvers.is_empty() {
            let mask = crate::carver::carve_chunk(
                &self.settings.carvers,
                self.seed,
                chunk_x,
                chunk_z,
                min_y,
                gen_height,
            );
            if !mask.is_empty() {
                for lz in 0..16usize {
                    for lx in 0..16usize {
                        let (wx, wz) = (base_x + lx as i32, base_z + lz as i32);
                        // `NoiseBasedChunkGenerator.carveColumn`: grass above a carved block
                        // re-grasses the dirt below it.
                        let mut has_grass = false;
                        for wy in (mask.min_y()..=mask.max_y()).rev() {
                            if !mask.is_carved(lx, wy, lz) {
                                continue;
                            }
                            let index = ((wy - min_y) as usize) * 256 + lz * 16 + lx;
                            if blocks[index] == pal.bedrock {
                                continue;
                            }
                            if blocks[index] == pal.grass_block || blocks[index] == pal.mycelium {
                                has_grass = true;
                            }
                            let carved_air = pal.air;
                            let state = match aquifer.as_mut() {
                                Some(aq) => {
                                    let substance = if wy > aquifer_skip_y {
                                        Some(aq.global_fluid_at(wy))
                                    } else {
                                        aq.compute_substance(wx, wy, wz, 0.0)
                                    };
                                    substance.map(|fluid| match fluid {
                                        Fluid::Water => pal.water,
                                        Fluid::Lava => pal.lava,
                                        Fluid::Air => carved_air,
                                    })
                                }
                                None if dim == DimensionKind::Nether && wy < sea_level => {
                                    Some(pal.lava)
                                }
                                None => Some(carved_air),
                            };
                            let Some(state) = state else {
                                continue;
                            };
                            blocks[index] = state;
                            if has_grass
                                && wy > min_y
                                && blocks[index - 256] == pal.dirt
                                && let (Some(material), Some(heights)) =
                                    (material, &surface_heights)
                            {
                                let top = material.top_material(
                                    &mut surface_env,
                                    &crate::material::ChunkColumns {
                                        blocks: &mut [],
                                        chunk_x,
                                        chunk_z,
                                        min_y,
                                        height: chunk_height,
                                        min_gen_y: min_y,
                                        gen_depth: gen_height,
                                    },
                                    heights,
                                    lx,
                                    lz,
                                    wy - 1,
                                    state == pal.water || state == pal.lava,
                                );
                                if let Some(top) = top {
                                    blocks[index - 256] = top;
                                }
                            }
                        }
                    }
                }
            }
        }

        let active_sections = if dim == DimensionKind::Overworld {
            let max_y = max_solid_y
                .iter()
                .copied()
                .max()
                .unwrap_or(min_y)
                .max(sea_level);
            (((max_y - min_y) as usize) / 16 + 1).min(sections)
        } else {
            ((gen_height as usize).div_ceil(16)).min(sections)
        };

        (chunk, active_sections)
    }
}

/// [PATCH NOTE: AVX2-TRILINEAR-4LANE] Evaluates `[z0, z0+d_x, z0+2*d_x, z0+3*d_x] > 0.0` in
/// one runtime-dispatched AVX2 `__m256d` compare, returning a 4-bit solid mask for `cell_w == 4`.
#[inline]
pub fn density_pos_mask_4x(z0: f64, d_x: f64) -> u8 {
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    {
        if std::arch::is_x86_feature_detected!("avx2") {
            return unsafe { density_pos_mask_4x_avx2(z0, d_x) };
        }
    }
    let mut mask = 0u8;
    let mut d = z0;
    for lane in 0..4 {
        if d > 0.0 {
            mask |= 1u8 << lane;
        }
        d += d_x;
    }
    mask
}

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
#[target_feature(enable = "avx2")]
unsafe fn density_pos_mask_4x_avx2(z0: f64, d_x: f64) -> u8 {
    #[cfg(target_arch = "x86")]
    use std::arch::x86::*;
    #[cfg(target_arch = "x86_64")]
    use std::arch::x86_64::*;

    let base = _mm256_set1_pd(z0);
    let step = _mm256_mul_pd(_mm256_set1_pd(d_x), _mm256_set_pd(3.0, 2.0, 1.0, 0.0));
    let vals = _mm256_add_pd(base, step);
    let zero = _mm256_setzero_pd();
    _mm256_movemask_pd(_mm256_cmp_pd::<_CMP_GT_OQ>(vals, zero)) as u8
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::biome::{Parameter, ParameterPoint};

    use ferrite_world::BlockFlags;

    struct TestBlockInfo;
    impl BlockInfo for TestBlockInfo {
        fn flags(&self, state: u32) -> BlockFlags {
            BlockFlags {
                air: state == 0,
                fluid: state == 4,
                motion_blocking: state != 0 && state != 4,
                leaves: false,
            }
        }
    }

    fn test_palette() -> TerrainPalette {
        TerrainPalette {
            air: 0,
            stone: 1,
            deepslate: 2,
            bedrock: 3,
            water: 4,
            grass_block: 5,
            dirt: 6,
            sand: 7,
            netherrack: 8,
            lava: 9,
            end_stone: 10,
            ..TerrainPalette::default()
        }
    }

    #[test]
    fn biome_ids_above_63_survive_in_generated_chunks() {
        // Regression: the chunk was built with 6 biome bits, so ids >= 64 failed to store and
        // every cell fell back to biome 0.
        let biomes = MultiNoiseBiomeSource::new(vec![(
            ParameterPoint {
                temperature: Parameter::span(-1.0, 1.0),
                humidity: Parameter::span(-1.0, 1.0),
                continentalness: Parameter::span(-1.0, 1.0),
                erosion: Parameter::span(-1.0, 1.0),
                depth: Parameter::span(-1.0, 1.0),
                weirdness: Parameter::span(-1.0, 1.0),
                offset: 0.0,
            },
            66,
        )]);
        let generator = NoiseChunkGenerator::overworld(12345, test_palette(), biomes);
        let chunk = generator.generate_chunk(0, 0, &TestBlockInfo);
        assert_eq!(chunk.sections()[9].biomes().get(10), Some(66));
    }

    #[test]
    fn generates_non_empty_overworld_chunk() {
        let palette = test_palette();
        let biomes = MultiNoiseBiomeSource::new(vec![(
            ParameterPoint {
                temperature: Parameter::span(-1.0, 1.0),
                humidity: Parameter::span(-1.0, 1.0),
                continentalness: Parameter::span(-1.0, 1.0),
                erosion: Parameter::span(-1.0, 1.0),
                depth: Parameter::span(-1.0, 1.0),
                weirdness: Parameter::span(-1.0, 1.0),
                offset: 0.0,
            },
            1,
        )]);
        let generator = NoiseChunkGenerator::overworld(12345, palette, biomes);
        let chunk = generator.generate_chunk(0, 0, &TestBlockInfo);
        assert_eq!(chunk.block(0, -64, 0), Some(palette.bedrock as u32));
    }

    #[test]
    fn generates_nether_and_end_dimensions() {
        let palette = test_palette();
        let biomes = MultiNoiseBiomeSource::new(vec![(
            ParameterPoint {
                temperature: Parameter::span(-1.0, 1.0),
                humidity: Parameter::span(-1.0, 1.0),
                continentalness: Parameter::span(-1.0, 1.0),
                erosion: Parameter::span(-1.0, 1.0),
                depth: Parameter::span(-1.0, 1.0),
                weirdness: Parameter::span(-1.0, 1.0),
                offset: 0.0,
            },
            1,
        )]);
        let nether = NoiseChunkGenerator::nether(42, palette, biomes);
        let n_chunk = nether.generate_chunk(0, 0, &TestBlockInfo);
        assert_eq!(n_chunk.sections().len(), 16);
        assert_eq!(n_chunk.block(0, 0, 0), Some(palette.bedrock as u32));
        assert_eq!(n_chunk.block(0, 127, 0), Some(palette.bedrock as u32));

        let end = NoiseChunkGenerator::end(
            42,
            palette,
            EndBiomeSource {
                the_end: 10,
                highlands: 11,
                midlands: 12,
                islands: 13,
                barrens: 14,
            },
        );
        let e_chunk = end.generate_chunk(0, 0, &TestBlockInfo);
        assert_eq!(e_chunk.sections().len(), 16);
        assert_eq!(end.biome_id_at(0, 64, 0), 10);
    }

    #[test]
    fn generates_chunks_in_parallel_deterministically() {
        let palette = test_palette();
        let biomes = MultiNoiseBiomeSource::new(vec![(
            ParameterPoint {
                temperature: Parameter::span(-1.0, 1.0),
                humidity: Parameter::span(-1.0, 1.0),
                continentalness: Parameter::span(-1.0, 1.0),
                erosion: Parameter::span(-1.0, 1.0),
                depth: Parameter::span(-1.0, 1.0),
                weirdness: Parameter::span(-1.0, 1.0),
                offset: 0.0,
            },
            1,
        )]);
        let generator = Arc::new(NoiseChunkGenerator::overworld(777, palette, biomes));
        let mut handles = Vec::new();
        for tid in 0..4 {
            let g = Arc::clone(&generator);
            handles.push(std::thread::spawn(move || {
                let c1 = g.generate_chunk(tid, -tid, &TestBlockInfo);
                let c2 = g.generate_chunk(tid, -tid, &TestBlockInfo);
                assert_eq!(c1.block(3, 64, 3), c2.block(3, 64, 3));
                assert_eq!(c1.block(0, -64, 0), Some(palette.bedrock as u32));
            }));
        }
        for h in handles {
            h.join().expect("worker thread panicked");
        }
    }
}
