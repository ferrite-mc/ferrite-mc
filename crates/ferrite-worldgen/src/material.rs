//! Vanilla 26.3's material system (`MaterialSystem`, `MaterialRule`, `MaterialCondition`): the
//! data-driven rules that turn the raw terrain into bedrock, surface layers and cave bands.
//!
//! Callers: `vanilla_loader` compiles `noise_settings.material_rule` into a [`MaterialSystem`];
//! `chunk_gen::NoiseChunkGenerator::generate_chunk_into_u16_with` runs it between the terrain
//! fill and the carvers. Data in: `worldgen/material_rule/**.json` and `material_condition/*.json`
//! (rules reference each other by name), the named noises of the dimension, and per-chunk block
//! columns; data out: the same block columns with the rule's states written in.

use std::path::Path;
use std::sync::Arc;

use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::density::NoiseMap;
use crate::noise::{NormalNoise, SimplexNoise};
use crate::random::{
    LegacyPositionalFactory, LegacyRandom, NoiseFactory, NoiseRandom, PositionalRandomFactory,
    XoroshiroRandom,
};

/// `VerticalAnchor`.
#[derive(Clone, Copy, Debug)]
pub enum Anchor {
    Absolute(i32),
    AboveBottom(i32),
    BelowTop(i32),
}

impl Anchor {
    fn parse(value: &Value) -> Option<Self> {
        let object = value.as_object()?;
        if let Some(y) = object.get("absolute") {
            return Some(Self::Absolute(y.as_i64()? as i32));
        }
        if let Some(y) = object.get("above_bottom") {
            return Some(Self::AboveBottom(y.as_i64()? as i32));
        }
        object
            .get("below_top")
            .map(|y| Self::BelowTop(y.as_i64().unwrap_or(0) as i32))
    }

    fn resolve(self, min_gen_y: i32, gen_depth: i32) -> i32 {
        match self {
            Self::Absolute(y) => y,
            Self::AboveBottom(n) => min_gen_y + n,
            Self::BelowTop(n) => min_gen_y + gen_depth - 1 - n,
        }
    }
}

/// A `PositionalRandomFactory` of either random algorithm.
#[derive(Clone, Copy, Debug)]
pub enum PositionalRandom {
    Xoroshiro(PositionalRandomFactory),
    Legacy(LegacyPositionalFactory),
}

impl PositionalRandom {
    /// `RandomState.random`: the root positional factory of the world seed.
    pub fn root(seed: u64, legacy: bool) -> Self {
        if legacy {
            Self::Legacy(LegacyRandom::new(seed).fork_positional_rng())
        } else {
            Self::Xoroshiro(XoroshiroRandom::from_seed(seed).fork_positional())
        }
    }

    /// `RandomState.getOrCreateRandomFactory(name)`.
    pub fn named(&self, name: &str) -> Self {
        match self {
            Self::Xoroshiro(f) => Self::Xoroshiro(f.from_hash_of(name).fork_positional()),
            Self::Legacy(f) => Self::Legacy(f.hash_of(name).fork_positional_rng()),
        }
    }

    fn at(&self, x: i32, y: i32, z: i32) -> PosRandom {
        match self {
            Self::Xoroshiro(f) => PosRandom::Xoroshiro(f.at(x, y, z)),
            Self::Legacy(f) => PosRandom::Legacy(f.at(x, y, z)),
        }
    }

    fn next_f32_at(&self, x: i32, y: i32, z: i32) -> f32 {
        match self {
            Self::Xoroshiro(f) => f.at(x, y, z).next_f32(),
            Self::Legacy(f) => f.at(x, y, z).next(24) as f32 / (1 << 24) as f32,
        }
    }

    fn next_f64_at(&self, x: i32, y: i32, z: i32) -> f64 {
        match self {
            Self::Xoroshiro(f) => f.at(x, y, z).next_f64(),
            Self::Legacy(f) => f.at(x, y, z).next_f64(),
        }
    }
}

/// A random positioned at a block.
enum PosRandom {
    Xoroshiro(XoroshiroRandom),
    Legacy(LegacyRandom),
}

impl PosRandom {
    fn next_f32(&mut self) -> f32 {
        match self {
            Self::Xoroshiro(r) => r.next_f32(),
            Self::Legacy(r) => r.next(24) as f32 / (1 << 24) as f32,
        }
    }

    fn next_int(&mut self, bound: i32) -> i32 {
        match self {
            Self::Xoroshiro(r) => r.next_i32_bound(bound),
            Self::Legacy(r) => r.next_int_bounded(bound),
        }
    }

    fn next_f64(&mut self) -> f64 {
        match self {
            Self::Xoroshiro(r) => r.next_f64(),
            Self::Legacy(r) => r.next_f64(),
        }
    }
}

/// The three `iceberg_*` noises for `frozenOceanExtension`.
struct FrozenOcean {
    pillar: Arc<NormalNoise>,
    pillar_roof: Arc<NormalNoise>,
    surface: Arc<NormalNoise>,
    frozen_ocean: u32,
    deep_frozen_ocean: u32,
    snow_block: u16,
    packed_ice: u16,
}

/// `Biome.getTemperature`: the biome's base temperature, its `frozen` modifier and the height
/// adjustment, with vanilla's `float` arithmetic.
struct TemperatureModel {
    /// `Biome.FROZEN_TEMPERATURE_NOISE`: `(noise, frequency, amplitude)` of the `NoiseStack`.
    frost: [(SimplexNoise, f64, f32); 3],
    /// `Biome.BIOME_INFO_NOISE`.
    info: SimplexNoise,
    /// `Biome.TEMPERATURE_NOISE`.
    height_noise: SimplexNoise,
    /// Per biome id: base temperature and whether the `frozen` modifier applies.
    biomes: std::collections::HashMap<u32, (f32, bool)>,
    sea_level: i32,
}

impl TemperatureModel {
    fn load(r: &Resolver) -> Self {
        let mut stack_random = LegacyRandom::new(3456);
        let mut layer = |frequency: f64, amplitude: f32| {
            (SimplexNoise::new(&mut stack_random), frequency, amplitude)
        };
        let frost = [
            layer(1.0, 0.142_857_15),
            layer(0.5, 0.285_714_3),
            layer(0.25, 0.571_428_6),
        ];
        let mut biomes = std::collections::HashMap::new();
        if let Ok(entries) = std::fs::read_dir(r.worldgen_dir.join("biome")) {
            for entry in entries.flatten() {
                let path = entry.path();
                let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                    continue;
                };
                let Some(json) = read_json(&path) else {
                    continue;
                };
                let Some(temperature) = json["temperature"].as_f64() else {
                    continue;
                };
                let frozen = json["temperature_modifier"].as_str() == Some("frozen");
                biomes.insert(
                    (r.biome_id)(&format!("minecraft:{stem}")),
                    (temperature as f32, frozen),
                );
            }
        }
        Self {
            frost,
            info: SimplexNoise::new(&mut LegacyRandom::new(2345)),
            height_noise: SimplexNoise::new(&mut LegacyRandom::new(1234)),
            biomes,
            sea_level: r.sea_level,
        }
    }

    /// `TemperatureModifier.FROZEN.modifyTemperature`.
    fn frozen(&self, x: i32, z: i32, temp: f32) -> f32 {
        let (fx, fz) = (f64::from(x), f64::from(z));
        let (ax, az) = (fx * 0.05, fz * 0.05);
        let mut frost = 0.0f32;
        for (noise, frequency, amplitude) in &self.frost {
            frost += amplitude * noise.sample_2d(ax * frequency, az * frequency) as f32;
        }
        let frost = f64::from(frost * 7.0);
        let info = f64::from(self.info.sample_2d(fx * 0.2, fz * 0.2) as f32);
        if frost + info < 0.3 {
            let detail = f64::from(self.info.sample_2d(fx * 0.09, fz * 0.09) as f32);
            if detail < 0.8 {
                return 0.2;
            }
        }
        temp
    }

    /// `Biome.getTemperature(pos, seaLevel)`.
    fn at(&self, biome: u32, x: i32, y: i32, z: i32) -> f32 {
        let Some(&(base, frozen)) = self.biomes.get(&biome) else {
            return 0.5;
        };
        let temp = if frozen {
            self.frozen(x, z, base)
        } else {
            base
        };
        if self.sea_level + 17 > y {
            return temp;
        }
        let noise =
            self.height_noise
                .sample_2d(f64::from(x as f32 / 8.0), f64::from(z as f32 / 8.0)) as f32
                * 8.0;
        temp - (noise + y as f32 - (self.sea_level + 17) as f32) * 0.05 / 40.0
    }
}

/// Fast biome membership test: O(1) bitmask for standard biome IDs `< 128`, with Vec fallback.
#[derive(Clone, Debug)]
pub struct BiomeSet {
    mask: u128,
    extra: Vec<u32>,
}

impl BiomeSet {
    fn from_ids(ids: Vec<u32>) -> Self {
        let mut mask = 0u128;
        let mut extra = Vec::new();
        for id in ids {
            if id < 128 {
                mask |= 1u128 << id;
            } else {
                extra.push(id);
            }
        }
        Self { mask, extra }
    }

    #[inline(always)]
    fn contains(&self, id: u32) -> bool {
        if id < 128 {
            (self.mask & (1u128 << id)) != 0
        } else {
            self.extra.contains(&id)
        }
    }
}

/// `MaterialCondition`, compiled.
#[derive(Clone, Debug)]
pub enum Cond {
    Biome(BiomeSet),
    Noise {
        noise: usize,
        min: f64,
        max: f64,
        is_3d: bool,
    },
    Gradient {
        random: usize,
        true_at: Anchor,
        false_at: Anchor,
    },
    Y {
        anchor: Anchor,
        surface_depth_multiplier: i32,
        add_stone_depth: bool,
    },
    Water {
        offset: i32,
        surface_depth_multiplier: i32,
        add_stone_depth: bool,
    },
    Steep,
    Not(Box<Cond>),
    Hole,
    AbovePreliminarySurface,
    /// `TemperatureCondition`: `Biome.coldEnoughToSnow` at the block.
    Temperature,
    StoneDepth {
        offset: i32,
        add_surface_depth: bool,
        secondary_depth_range: i32,
        ceiling: bool,
    },
}

/// `MaterialRule`, compiled.
#[derive(Clone, Debug)]
pub enum Rule {
    Block(u16),
    Bandlands,
    Sequence(Vec<Rule>),
    Condition(Cond, Box<Rule>),
    OreVein(OreVein),
}

/// `OreVeinRule`, compiled; `vein` indexes the dimension's compiled vein functions.
#[derive(Clone, Debug)]
pub struct OreVein {
    pub vein: usize,
    pub ore: u16,
    pub raw_ore: u16,
    pub filler: u16,
    pub raw_ore_chance: f32,
}

/// The density function references of one `ore_vein` rule.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OreVeinSpec {
    pub density: String,
    pub richness: String,
    pub filler_gap: String,
}

/// Every `ore_vein` rule reachable from `rule` (following `material_rule` references), once each.
pub fn ore_vein_specs(rule: &Value, worldgen_dir: &Path) -> Vec<OreVeinSpec> {
    fn walk(value: &Value, dir: &Path, out: &mut Vec<OreVeinSpec>, depth: u32) {
        if depth > 64 {
            return;
        }
        if let Some(name) = value.as_str() {
            if let Some(json) = read_json(&reference_path(dir, "material_rule", name)) {
                walk(&json, dir, out, depth + 1);
            }
            return;
        }
        match value["type"]
            .as_str()
            .map(|t| t.trim_start_matches("minecraft:"))
        {
            Some("sequence") => {
                for v in value["sequence"].as_array().into_iter().flatten() {
                    walk(v, dir, out, depth + 1);
                }
            }
            Some("condition") => walk(&value["then_run"], dir, out, depth + 1),
            Some("ore_vein") => {
                let name = |key: &str| value[key].as_str().map(str::to_owned);
                if let (Some(density), Some(richness), Some(filler_gap)) =
                    (name("density"), name("richness"), name("filler_gap"))
                {
                    let spec = OreVeinSpec {
                        density,
                        richness,
                        filler_gap,
                    };
                    if !out.contains(&spec) {
                        out.push(spec);
                    }
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    walk(rule, worldgen_dir, &mut out, 0);
    out
}

/// The world access a surface build needs besides the block columns.
pub trait SurfaceEnv {
    /// The biome the biome source reports for a quart position (`BiomeResolver.getNoiseBiome`).
    fn noise_biome(&mut self, quart_x: i32, quart_y: i32, quart_z: i32) -> u32;
    /// Fast path: returns `Some(biome)` when all 8 corners of the quart cell
    /// `(px..=px+1, py..=py+1, pz..=pz+1)` are already cached and identical.
    fn uniform_quart_biome(&self, _px: i32, _py: i32, _pz: i32) -> Option<u32> {
        None
    }
    /// `chunk_surface_level` at a block column (the preliminary surface height).
    fn preliminary_surface(&mut self, block_x: i32, block_z: i32) -> f32;
    /// The vein density, richness and filler gap functions of ore vein `vein` at a block.
    fn vein_density(&mut self, _vein: usize, _x: i32, _y: i32, _z: i32) -> f32 {
        0.0
    }
    fn vein_richness(&mut self, _vein: usize, _x: i32, _y: i32, _z: i32) -> f32 {
        0.0
    }
    fn vein_filler_gap(&mut self, _vein: usize, _x: i32, _y: i32, _z: i32) -> f32 {
        0.0
    }
    /// `false` when ore vein `vein` cannot place a block at height `y`, whatever x and z are.
    fn vein_may_apply(&mut self, _vein: usize, _y: i32) -> bool {
        true
    }
}

/// Where a chunk's blocks live: `blocks[(y - min_y) * 256 + local_z * 16 + local_x]`.
pub struct ChunkColumns<'a> {
    pub blocks: &'a mut [u16],
    pub chunk_x: i32,
    pub chunk_z: i32,
    /// `LevelHeightAccessor` range of the chunk.
    pub min_y: i32,
    pub height: i32,
    /// The noise settings' generation range, which anchors resolve against.
    pub min_gen_y: i32,
    pub gen_depth: i32,
}

/// The block states the surface build itself needs.
#[derive(Clone, Copy, Debug)]
pub struct SurfaceStates {
    pub air: u16,
    pub water: u16,
    pub lava: u16,
    pub default_block: u16,
}

/// `rule` for a block that is below the preliminary surface: `above_preliminary_surface` is false
/// there, so every `condition(above_preliminary_surface, ..)` node can never apply and is dropped.
/// `None` when nothing is left.
fn prune_above_surface(rule: &Rule) -> Option<Rule> {
    match rule {
        Rule::Condition(Cond::AbovePreliminarySurface, _) => None,
        Rule::Condition(cond, then) => {
            prune_above_surface(then).map(|then| Rule::Condition(cond.clone(), Box::new(then)))
        }
        Rule::Sequence(rules) => {
            let kept: Vec<Rule> = rules.iter().filter_map(prune_above_surface).collect();
            if kept.is_empty() {
                None
            } else {
                Some(Rule::Sequence(kept))
            }
        }
        other => Some(other.clone()),
    }
}

/// `true` when evaluating `cond` can look a biome up. Biome lookups search the biome tree, whose
/// thread-local `lastResult` hint (vanilla's, observable on exact ties) depends on the order of
/// the searches, so a rule that may query biomes is never skipped.
fn cond_looks_up_biomes(cond: &Cond) -> bool {
    match cond {
        Cond::Biome(_) | Cond::Temperature => true,
        Cond::Not(inner) => cond_looks_up_biomes(inner),
        _ => false,
    }
}

/// Conservative test: `false` only when `rule` provably yields nothing at height `y` for every
/// column (a `vertical_gradient` already past its false anchor, or an ore vein whose height gate
/// is closed).
fn rule_may_apply<E: SurfaceEnv + ?Sized>(
    rule: &Rule,
    y: i32,
    (min_gen_y, gen_depth): (i32, i32),
    env: &mut E,
) -> bool {
    match rule {
        Rule::Block(_) | Rule::Bandlands => true,
        Rule::Sequence(rules) => rules
            .iter()
            .any(|r| rule_may_apply(r, y, (min_gen_y, gen_depth), env)),
        Rule::Condition(
            Cond::Gradient {
                true_at, false_at, ..
            },
            then,
        ) => {
            (y <= true_at.resolve(min_gen_y, gen_depth)
                || y < false_at.resolve(min_gen_y, gen_depth))
                && rule_may_apply(then, y, (min_gen_y, gen_depth), env)
        }
        Rule::Condition(cond, _) if cond_looks_up_biomes(cond) => true,
        Rule::Condition(_, then) => rule_may_apply(then, y, (min_gen_y, gen_depth), env),
        Rule::OreVein(vein) => env.vein_may_apply(vein.vein, y),
    }
}

/// `MaterialSystem`.
pub struct MaterialSystem {
    rule: Rule,
    /// `rule` for blocks below the preliminary surface: every `above_preliminary_surface` branch
    /// is false there, so it is dropped.
    rule_below: Rule,
    noise_names: Vec<String>,
    noises: Vec<Arc<NormalNoise>>,
    gradients: Vec<PositionalRandom>,
    noise_random: PositionalRandom,
    ore_random: PositionalRandom,
    surface_noise: Arc<NormalNoise>,
    surface_secondary: Arc<NormalNoise>,
    clay_offset: Option<Arc<NormalNoise>>,
    clay_bands: Vec<u16>,
    badlands: Option<BadlandsNoises>,
    biome_zoom_seed: i64,
    states: SurfaceStates,
    eroded_badlands: Option<u32>,
    frozen_ocean: Option<FrozenOcean>,
    temperature: TemperatureModel,
    sea_level: i32,
}

struct BadlandsNoises {
    pillar: Arc<NormalNoise>,
    pillar_roof: Arc<NormalNoise>,
    surface: Arc<NormalNoise>,
}

impl std::fmt::Debug for MaterialSystem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MaterialSystem")
            .field("noises", &self.noise_names)
            .finish_non_exhaustive()
    }
}

/// What the loader needs to turn names into ids.
pub struct Resolver<'a> {
    pub worldgen_dir: &'a Path,
    pub biome_id: &'a dyn Fn(&str) -> u32,
    pub block_state: &'a dyn Fn(&str) -> u16,
    pub noises: &'a NoiseMap,
    /// The density function names of the dimension's compiled ore veins.
    pub vein_names: &'a [String],
    pub seed: u64,
    pub legacy_random: bool,
    pub sea_level: i32,
    pub states: SurfaceStates,
}

#[derive(Default)]
struct Compiler {
    noise_names: Vec<String>,
    gradient_names: Vec<String>,
}

impl Compiler {
    fn noise(&mut self, name: &str) -> usize {
        if let Some(i) = self.noise_names.iter().position(|n| n == name) {
            return i;
        }
        self.noise_names.push(name.to_string());
        self.noise_names.len() - 1
    }

    fn gradient(&mut self, name: &str) -> usize {
        if let Some(i) = self.gradient_names.iter().position(|n| n == name) {
            return i;
        }
        self.gradient_names.push(name.to_string());
        self.gradient_names.len() - 1
    }
}

fn read_json(path: &Path) -> Option<Value> {
    serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
}

fn reference_path(dir: &Path, kind: &str, name: &str) -> std::path::PathBuf {
    dir.join(kind).join(format!(
        "{}.json",
        name.strip_prefix("minecraft:").unwrap_or(name)
    ))
}

fn compile_rule(value: &Value, r: &Resolver, c: &mut Compiler, depth: u32) -> Option<Rule> {
    if depth > 64 {
        return None;
    }
    if let Some(name) = value.as_str() {
        let json = read_json(&reference_path(r.worldgen_dir, "material_rule", name))?;
        return compile_rule(&json, r, c, depth + 1);
    }
    let kind = value["type"].as_str()?.trim_start_matches("minecraft:");
    match kind {
        "block" => {
            let state = &value["result_state"];
            let name = state.as_str().or_else(|| state["Name"].as_str())?;
            Some(Rule::Block((r.block_state)(name)))
        }
        "bandlands" => Some(Rule::Bandlands),
        "sequence" => Some(Rule::Sequence(
            value["sequence"]
                .as_array()?
                .iter()
                .map(|v| compile_rule(v, r, c, depth + 1))
                .collect::<Option<Vec<_>>>()?,
        )),
        "condition" => Some(Rule::Condition(
            compile_cond(&value["if_true"], r, c, depth + 1)?,
            Box::new(compile_rule(&value["then_run"], r, c, depth + 1)?),
        )),
        "ore_vein" => {
            let density = value["density"].as_str()?;
            Some(Rule::OreVein(OreVein {
                vein: r.vein_names.iter().position(|n| n == density)?,
                ore: (r.block_state)(value["ore_block"].as_str()?),
                raw_ore: (r.block_state)(value["raw_ore_block"].as_str()?),
                filler: (r.block_state)(value["filler_block"].as_str()?),
                raw_ore_chance: value["raw_ore_chance"].as_f64()? as f32,
            }))
        }
        _ => None,
    }
}

fn compile_cond(value: &Value, r: &Resolver, c: &mut Compiler, depth: u32) -> Option<Cond> {
    if depth > 64 {
        return None;
    }
    if let Some(name) = value.as_str() {
        let json = read_json(&reference_path(r.worldgen_dir, "material_condition", name))?;
        return compile_cond(&json, r, c, depth + 1);
    }
    let kind = value["type"].as_str()?.trim_start_matches("minecraft:");
    let int = |key: &str| value[key].as_i64().unwrap_or(0) as i32;
    let flag = |key: &str| value[key].as_bool().unwrap_or(false);
    Some(match kind {
        "biome" => {
            let ids = match &value["biome_is"] {
                Value::String(s) => vec![(r.biome_id)(s)],
                Value::Array(a) => a
                    .iter()
                    .filter_map(Value::as_str)
                    .map(|s| (r.biome_id)(s))
                    .collect(),
                _ => return None,
            };
            Cond::Biome(BiomeSet::from_ids(ids))
        }
        "noise_threshold" => Cond::Noise {
            noise: c.noise(value["noise"].as_str()?),
            min: value["min_threshold"].as_f64()?,
            max: value["max_threshold"].as_f64()?,
            is_3d: flag("is_3d"),
        },
        "vertical_gradient" => Cond::Gradient {
            random: c.gradient(value["random_name"].as_str()?),
            true_at: Anchor::parse(&value["true_at_and_below"])?,
            false_at: Anchor::parse(&value["false_at_and_above"])?,
        },
        "y_above" => Cond::Y {
            anchor: Anchor::parse(&value["anchor"])?,
            surface_depth_multiplier: int("surface_depth_multiplier"),
            add_stone_depth: flag("add_stone_depth"),
        },
        "water" => Cond::Water {
            offset: int("offset"),
            surface_depth_multiplier: int("surface_depth_multiplier"),
            add_stone_depth: flag("add_stone_depth"),
        },
        "steep" => Cond::Steep,
        "not" => Cond::Not(Box::new(compile_cond(&value["invert"], r, c, depth + 1)?)),
        "hole" => Cond::Hole,
        "above_preliminary_surface" => Cond::AbovePreliminarySurface,
        "temperature" => Cond::Temperature,
        "stone_depth" => Cond::StoneDepth {
            offset: int("offset"),
            add_surface_depth: flag("add_surface_depth"),
            secondary_depth_range: int("secondary_depth_range"),
            ceiling: value["surface_type"].as_str() == Some("ceiling"),
        },
        _ => return None,
    })
}

/// `Mth.floor(double)`.
fn floor(value: f64) -> i32 {
    value.floor() as i32
}

/// Memo of [`corner_fiddle`] over the quart corners a chunk's surface build reads (6 x 6 columns
/// and the chunk's height). Neighbouring blocks, columns and heights share their corners, so each
/// corner's six-step LCG chain runs once per chunk instead of once per quart change per column.
struct JitterMemo {
    min_x: i32,
    min_y: i32,
    min_z: i32,
    height: usize,
    /// `NaN` in the first slot marks an unfilled corner (real values are within +-0.45).
    data: Vec<[f64; 3]>,
}

impl JitterMemo {
    const WIDTH: i32 = 6;

    fn new(min_x: i32, min_y: i32, min_z: i32, height: usize) -> Self {
        Self {
            min_x,
            min_y,
            min_z,
            height,
            data: vec![[f64::NAN; 3]; height * (Self::WIDTH * Self::WIDTH) as usize],
        }
    }

    #[inline]
    fn corner(&mut self, seed: i64, x: i32, y: i32, z: i32) -> [f64; 3] {
        let (dx, dy, dz) = (x - self.min_x, y - self.min_y, z - self.min_z);
        if (0..Self::WIDTH).contains(&dx)
            && (0..Self::WIDTH).contains(&dz)
            && dy >= 0
            && (dy as usize) < self.height
        {
            let slot = &mut self.data[(dy as usize * Self::WIDTH as usize + dz as usize)
                * Self::WIDTH as usize
                + dx as usize];
            if slot[0].is_nan() {
                *slot = corner_fiddle(seed, x, y, z);
            }
            *slot
        } else {
            corner_fiddle(seed, x, y, z)
        }
    }
}

/// Per-column and per-block state the conditions read (`MaterialRuleContext`).
struct Ctx<'a, E: SurfaceEnv + ?Sized> {
    sys: &'a MaterialSystem,
    env: &'a mut E,
    min_gen_y: i32,
    gen_depth: i32,
    col_stamp: i32,
    x: i32,
    y: i32,
    z: i32,
    gradient_x: i32,
    gradient_z: i32,
    surface_depth: i32,
    stone_above: i32,
    stone_below: i32,
    water_height: i32,
    secondary: Option<f64>,
    min_surface_level: Option<i32>,
    biome: Option<u32>,
    quart_jitter_key: (i32, i32, i32),
    quart_jitter: [[f64; 3]; 8],
    jitter_memo: Option<JitterMemo>,
    /// The last quart cell whose eight corners were uniform, and its biome. A cell found uniform
    /// stays so (the grid only ever gains entries), so the lookup is skipped for the next blocks.
    uniform_cell: Option<((i32, i32, i32), u32)>,
    noise_2d: Vec<(i32, f64)>,
    noise_3d: Vec<(i64, f64)>,
}

impl<E: SurfaceEnv + ?Sized> Ctx<'_, E> {
    #[inline]
    fn biome(&mut self) -> u32 {
        if let Some(b) = self.biome {
            return b;
        }
        let (abs_x, abs_y, abs_z) = (self.x - 2, self.y - 2, self.z - 2);
        let (px, py, pz) = (abs_x >> 2, abs_y >> 2, abs_z >> 2);
        let uniform = match self.uniform_cell {
            Some((key, biome)) if key == (px, py, pz) => Some(biome),
            _ => {
                let found = self.env.uniform_quart_biome(px, py, pz);
                if let Some(biome) = found {
                    self.uniform_cell = Some(((px, py, pz), biome));
                }
                found
            }
        };
        let b = if let Some(uniform) = uniform {
            uniform
        } else {
            if self.quart_jitter_key != (px, py, pz) {
                self.quart_jitter_key = (px, py, pz);
                let seed = self.sys.biome_zoom_seed;
                for (i, slot) in self.quart_jitter.iter_mut().enumerate() {
                    let cx = if i & 4 == 0 { px } else { px + 1 };
                    let cy = if i & 2 == 0 { py } else { py + 1 };
                    let cz = if i & 1 == 0 { pz } else { pz + 1 };
                    *slot = match &mut self.jitter_memo {
                        Some(memo) => memo.corner(seed, cx, cy, cz),
                        None => corner_fiddle(seed, cx, cy, cz),
                    };
                }
            }
            let (fx, fy, fz) = (
                f64::from(abs_x & 3) * 0.25,
                f64::from(abs_y & 3) * 0.25,
                f64::from(abs_z & 3) * 0.25,
            );
            let mut min_i = 0;
            let mut min_distance = f64::INFINITY;
            for (i, &[jx, jy, jz]) in self.quart_jitter.iter().enumerate() {
                let dx = (if i & 4 == 0 { fx } else { fx - 1.0 }) + jx;
                let dy = (if i & 2 == 0 { fy } else { fy - 1.0 }) + jy;
                let dz = (if i & 1 == 0 { fz } else { fz - 1.0 }) + jz;
                let distance = dz * dz + dy * dy + dx * dx;
                if min_distance > distance {
                    min_i = i;
                    min_distance = distance;
                }
            }
            self.env.noise_biome(
                if min_i & 4 == 0 { px } else { px + 1 },
                if min_i & 2 == 0 { py } else { py + 1 },
                if min_i & 1 == 0 { pz } else { pz + 1 },
            )
        };
        self.biome = Some(b);
        b
    }

    #[inline]
    fn secondary(&mut self) -> f64 {
        if let Some(v) = self.secondary {
            return v;
        }
        let v = self
            .sys
            .surface_secondary
            .get_value(f64::from(self.x), 0.0, f64::from(self.z));
        self.secondary = Some(v);
        v
    }

    #[inline]
    fn min_surface_level(&mut self) -> i32 {
        if let Some(v) = self.min_surface_level {
            return v;
        }
        let level = self.env.preliminary_surface(self.x, self.z);
        let v = floor(f64::from(level)) + self.surface_depth - 8;
        self.min_surface_level = Some(v);
        v
    }

    #[inline]
    fn noise(&mut self, index: usize, is_3d: bool) -> f64 {
        if is_3d {
            let key = ((self.col_stamp as i64) << 32) | (self.y as u32 as i64);
            let (stamp, val) = self.noise_3d[index];
            if stamp == key {
                return val;
            }
            let v = self.sys.noises[index].get_value(
                f64::from(self.x),
                f64::from(self.y),
                f64::from(self.z),
            );
            self.noise_3d[index] = (key, v);
            v
        } else {
            let (stamp, val) = self.noise_2d[index];
            if stamp == self.col_stamp {
                return val;
            }
            let v = self.sys.noises[index].get_value(f64::from(self.x), 0.0, f64::from(self.z));
            self.noise_2d[index] = (self.col_stamp, v);
            v
        }
    }

    #[inline]
    fn test(&mut self, cond: &Cond) -> bool {
        match cond {
            Cond::Biome(ids) => {
                let biome = self.biome();
                ids.contains(biome)
            }
            Cond::Noise {
                noise,
                min,
                max,
                is_3d,
            } => {
                let v = self.noise(*noise, *is_3d);
                v >= *min && v <= *max
            }
            Cond::Gradient {
                random,
                true_at,
                false_at,
            } => {
                let t = true_at.resolve(self.min_gen_y, self.gen_depth);
                let f = false_at.resolve(self.min_gen_y, self.gen_depth);
                if self.y <= t {
                    return true;
                }
                if self.y >= f {
                    return false;
                }
                let probability = 1.0 + f64::from(self.y - t) / f64::from(f - t) * (0.0 - 1.0);
                f64::from(self.sys.gradients[*random].next_f32_at(self.x, self.y, self.z))
                    < probability
            }
            Cond::Y {
                anchor,
                surface_depth_multiplier,
                add_stone_depth,
            } => {
                let stone = if *add_stone_depth {
                    self.stone_above
                } else {
                    0
                };
                self.y + stone
                    >= anchor.resolve(self.min_gen_y, self.gen_depth)
                        + self.surface_depth * surface_depth_multiplier
            }
            Cond::Water {
                offset,
                surface_depth_multiplier,
                add_stone_depth,
            } => {
                let stone = if *add_stone_depth {
                    self.stone_above
                } else {
                    0
                };
                self.water_height == i32::MIN
                    || self.y + stone
                        >= self.water_height
                            + offset
                            + self.surface_depth * surface_depth_multiplier
            }
            Cond::Steep => self.gradient_x <= -4 || self.gradient_z >= 4,
            Cond::Not(inner) => !self.test(inner),
            Cond::Hole => self.surface_depth <= 0,
            Cond::AbovePreliminarySurface => self.y >= self.min_surface_level(),
            Cond::Temperature => {
                let biome = self.biome();
                self.sys.temperature.at(biome, self.x, self.y, self.z) < 0.15
            }
            Cond::StoneDepth {
                offset,
                add_surface_depth,
                secondary_depth_range,
                ceiling,
            } => {
                let stone = if *ceiling {
                    self.stone_below
                } else {
                    self.stone_above
                };
                let surface = if *add_surface_depth {
                    self.surface_depth
                } else {
                    0
                };
                let secondary = if *secondary_depth_range == 0 {
                    0
                } else {
                    // `Mth.map(value, -1, 1, 0, range)` truncated.
                    let t = (self.secondary() + 1.0) / 2.0;
                    (t * f64::from(*secondary_depth_range)) as i32
                };
                stone <= 1 + offset + surface + secondary
            }
        }
    }

    /// `OreVeinRule.compile`'s evaluator.
    fn apply_vein(&mut self, vein: &OreVein) -> Option<u16> {
        let (x, y, z) = (self.x, self.y, self.z);
        let density = self.env.vein_density(vein.vein, x, y, z);
        if density <= 0.0 {
            return None;
        }
        let mut random = self.sys.ore_random.at(x, y, z);
        if random.next_f32() > density {
            return None;
        }
        let richness = self.env.vein_richness(vein.vein, x, y, z);
        if random.next_f32() < richness && self.env.vein_filler_gap(vein.vein, x, y, z) < 0.0 {
            Some(if random.next_f32() < vein.raw_ore_chance {
                vein.raw_ore
            } else {
                vein.ore
            })
        } else {
            Some(vein.filler)
        }
    }

    fn apply(&mut self, rule: &Rule) -> Option<u16> {
        match rule {
            Rule::Block(state) => Some(*state),
            Rule::Bandlands => Some(self.sys.band(self.x, self.y, self.z)),
            Rule::Sequence(rules) => rules.iter().find_map(|r| self.apply(r)),
            Rule::Condition(cond, then) => {
                if self.test(cond) {
                    self.apply(then)
                } else {
                    None
                }
            }
            Rule::OreVein(vein) => self.apply_vein(vein),
        }
    }
}

/// `LinearCongruentialGenerator.next`.
#[inline(always)]
fn lcg_next(rval: i64, c: i64) -> i64 {
    rval.wrapping_mul(
        rval.wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407),
    )
    .wrapping_add(c)
}

#[inline(always)]
fn fiddle(rval: i64) -> f64 {
    (((rval >> 24) & 1023) as f64 / 1024.0 - 0.5) * 0.9
}

#[inline(always)]
fn corner_fiddle(seed: i64, x: i32, y: i32, z: i32) -> [f64; 3] {
    let mut r = lcg_next(seed, i64::from(x));
    r = lcg_next(r, i64::from(y));
    r = lcg_next(r, i64::from(z));
    r = lcg_next(r, i64::from(x));
    r = lcg_next(r, i64::from(y));
    r = lcg_next(r, i64::from(z));
    let fx = fiddle(r);
    r = lcg_next(r, seed);
    let fy = fiddle(r);
    r = lcg_next(r, seed);
    let fz = fiddle(r);
    [fx, fy, fz]
}

fn fiddled_distance(seed: i64, x: i32, y: i32, z: i32, dx: f64, dy: f64, dz: f64) -> f64 {
    let [fx, fy, fz] = corner_fiddle(seed, x, y, z);
    let sq = |v: f64| v * v;
    sq(dz + fz) + sq(dy + fy) + sq(dx + fx)
}

/// `BiomeManager.obfuscateSeed`.
pub fn obfuscate_seed(seed: u64) -> i64 {
    let digest = Sha256::digest(seed.to_le_bytes());
    i64::from_le_bytes(digest[0..8].try_into().expect("8 bytes"))
}

impl MaterialSystem {
    /// Compiles a dimension's `material_rule` (a reference name or an inline object).
    pub fn load(rule: &Value, r: &Resolver) -> Option<Self> {
        let mut compiler = Compiler::default();
        let compiled = compile_rule(rule, r, &mut compiler, 0)?;
        let noise_of = |name: &str| r.noises.get(name).cloned();
        let noises = compiler
            .noise_names
            .iter()
            .map(|n| noise_of(n))
            .collect::<Option<Vec<_>>>()?;
        let root = PositionalRandom::root(r.seed, r.legacy_random);
        let gradients = compiler
            .gradient_names
            .iter()
            .map(|n| root.named(n))
            .collect();
        let clay_offset = noise_of("minecraft:clay_bands_offset");
        let clay_bands = match root {
            PositionalRandom::Xoroshiro(f) if clay_offset.is_some() => {
                generate_bands(&mut f.from_hash_of("minecraft:clay_bands"), r.block_state)
            }
            _ => Vec::new(),
        };
        let badlands = match (
            noise_of("minecraft:badlands_pillar"),
            noise_of("minecraft:badlands_pillar_roof"),
            noise_of("minecraft:badlands_surface"),
        ) {
            (Some(pillar), Some(pillar_roof), Some(surface)) => Some(BadlandsNoises {
                pillar,
                pillar_roof,
                surface,
            }),
            _ => None,
        };
        let frozen_ocean = match (
            noise_of("minecraft:iceberg_pillar"),
            noise_of("minecraft:iceberg_pillar_roof"),
            noise_of("minecraft:iceberg_surface"),
        ) {
            (Some(pillar), Some(pillar_roof), Some(surface)) => Some(FrozenOcean {
                pillar,
                pillar_roof,
                surface,
                frozen_ocean: (r.biome_id)("minecraft:frozen_ocean"),
                deep_frozen_ocean: (r.biome_id)("minecraft:deep_frozen_ocean"),
                snow_block: (r.block_state)("minecraft:snow_block"),
                packed_ice: (r.block_state)("minecraft:packed_ice"),
            }),
            _ => None,
        };
        Some(Self {
            rule_below: prune_above_surface(&compiled).unwrap_or(Rule::Sequence(Vec::new())),
            rule: compiled,
            noise_names: compiler.noise_names,
            noises,
            gradients,
            noise_random: root,
            ore_random: root.named("minecraft:ore"),
            surface_noise: noise_of("minecraft:surface")?,
            surface_secondary: noise_of("minecraft:surface_secondary")?,
            clay_offset,
            clay_bands,
            badlands,
            biome_zoom_seed: obfuscate_seed(r.seed),
            states: r.states,
            eroded_badlands: Some((r.biome_id)("minecraft:eroded_badlands")),
            frozen_ocean,
            temperature: TemperatureModel::load(r),
            sea_level: r.sea_level,
        })
    }

    /// `BiomeManager.getBiome(x, y, z)`: the fuzzy block-resolution biome.
    #[inline]
    pub fn biome_at<E: SurfaceEnv + ?Sized>(&self, env: &mut E, x: i32, y: i32, z: i32) -> u32 {
        let (abs_x, abs_y, abs_z) = (x - 2, y - 2, z - 2);
        let (px, py, pz) = (abs_x >> 2, abs_y >> 2, abs_z >> 2);
        if let Some(uniform) = env.uniform_quart_biome(px, py, pz) {
            return uniform;
        }
        let (fx, fy, fz) = (
            f64::from(abs_x & 3) / 4.0,
            f64::from(abs_y & 3) / 4.0,
            f64::from(abs_z & 3) / 4.0,
        );
        let mut min_i = 0;
        let mut min_distance = f64::INFINITY;
        for i in 0..8 {
            let (x_even, y_even, z_even) = (i & 4 == 0, i & 2 == 0, i & 1 == 0);
            let distance = fiddled_distance(
                self.biome_zoom_seed,
                if x_even { px } else { px + 1 },
                if y_even { py } else { py + 1 },
                if z_even { pz } else { pz + 1 },
                if x_even { fx } else { fx - 1.0 },
                if y_even { fy } else { fy - 1.0 },
                if z_even { fz } else { fz - 1.0 },
            );
            if min_distance > distance {
                min_i = i;
                min_distance = distance;
            }
        }
        env.noise_biome(
            if min_i & 4 == 0 { px } else { px + 1 },
            if min_i & 2 == 0 { py } else { py + 1 },
            if min_i & 1 == 0 { pz } else { pz + 1 },
        )
    }

    fn band(&self, x: i32, y: i32, z: i32) -> u16 {
        if self.clay_bands.is_empty() {
            return self.states.default_block;
        }
        let offset = self.clay_offset.as_ref().map_or(0, |n| {
            round_f32(n.get_value(f64::from(x), 0.0, f64::from(z)) as f32 * 4.0)
        });
        let len = self.clay_bands.len() as i32;
        self.clay_bands[(y + offset + len).rem_euclid(len) as usize]
    }

    fn surface_depth(&self, x: i32, z: i32) -> i32 {
        let noise = self
            .surface_noise
            .get_value(f64::from(x), 0.0, f64::from(z));
        (noise * 2.75 + 3.0 + self.noise_random.next_f64_at(x, 0, z) * 0.25) as i32
    }

    /// `MaterialSystem.buildSurface`: applies the rule to every block column of the chunk.
    pub fn build_surface<E: SurfaceEnv + ?Sized>(
        &self,
        env: &mut E,
        chunk: &mut ChunkColumns<'_>,
    ) -> [i32; 256] {
        let (min_y, height) = (chunk.min_y, chunk.height);
        let max_y = min_y + height - 1;
        let air = self.states.air;
        let is_fluid = |s: u16| s == self.states.water || s == self.states.lava;
        let index = |y: i32, col: usize| ((y - min_y) as usize) * 256 + col;
        let block_at = |blocks: &[u16], y: i32, col: usize| {
            if y < min_y || y > max_y {
                air
            } else {
                blocks[index(y, col)]
            }
        };
        // `Heightmap.WORLD_SURFACE_WG`: one above the highest non-air block.
        let mut heights = [min_y; 256];
        for (col, h) in heights.iter_mut().enumerate() {
            for y in (min_y..=max_y).rev() {
                if chunk.blocks[index(y, col)] != air {
                    *h = y + 1;
                    break;
                }
            }
        }
        let (base_x, base_z) = (chunk.chunk_x * 16, chunk.chunk_z * 16);
        let mut ctx = self.new_ctx(env, chunk.min_gen_y, chunk.gen_depth);
        let min_quart_y = (min_y - 2) >> 2;
        let top_quart_y = ((max_y - 2) >> 2) + 1;
        ctx.jitter_memo = Some(JitterMemo::new(
            (base_x - 2) >> 2,
            min_quart_y,
            (base_z - 2) >> 2,
            (top_quart_y - min_quart_y + 1).max(0) as usize,
        ));
        // Below the preliminary surface only the bedrock/deepslate gradients and the ore veins
        // can apply; heights where none of them can are skipped without evaluating a rule.
        let anchors = (chunk.min_gen_y, chunk.gen_depth);
        let below_may_apply: Vec<bool> = (min_y..=max_y)
            .map(|y| rule_may_apply(&self.rule_below, y, anchors, &mut *ctx.env))
            .collect();
        for lx in 0..16usize {
            for lz in 0..16usize {
                let col = lz * 16 + lx;
                let (wx, wz) = (base_x + lx as i32, base_z + lz as i32);
                let starting_height = heights[col] + 1;
                let surface_biome = self.biome_at(ctx.env, wx, starting_height, wz);
                let height_now = if Some(surface_biome) == self.eroded_badlands {
                    self.eroded_badlands_extension(chunk, col, wx, wz, starting_height);
                    let mut h = heights[col];
                    for y in (min_y..=max_y).rev() {
                        if chunk.blocks[index(y, col)] != air {
                            h = y + 1;
                            break;
                        }
                    }
                    h
                } else {
                    heights[col]
                };
                let top = height_now + 1;
                heights[col] = height_now;
                let gx =
                    heights[lz * 16 + (lx + 1).min(15)] - heights[lz * 16 + lx.saturating_sub(1)];
                let gz =
                    heights[(lz + 1).min(15) * 16 + lx] - heights[lz.saturating_sub(1) * 16 + lx];
                ctx.col_stamp = col as i32;
                ctx.x = wx;
                ctx.z = wz;
                ctx.gradient_x = gx;
                ctx.gradient_z = gz;
                ctx.surface_depth = self.surface_depth(wx, wz);
                ctx.secondary = None;
                ctx.min_surface_level = None;
                let mut stone_above = 0;
                let mut water_height = i32::MIN;
                let mut next_ceiling_stone_y = i32::MAX;
                for y in (min_y..=top).rev() {
                    let old = block_at(chunk.blocks, y, col);
                    if old == air {
                        stone_above = 0;
                        water_height = i32::MIN;
                    } else if is_fluid(old) {
                        if water_height == i32::MIN {
                            water_height = y + 1;
                        }
                    } else {
                        if next_ceiling_stone_y >= y {
                            next_ceiling_stone_y = i32::MIN;
                            let mut look = y - 1;
                            while look >= min_y - 1 {
                                let next = block_at(chunk.blocks, look, col);
                                if next == air || is_fluid(next) {
                                    next_ceiling_stone_y = look + 1;
                                    break;
                                }
                                look -= 1;
                            }
                        }
                        stone_above += 1;
                        if y < min_y || y > max_y {
                            continue;
                        }
                        ctx.y = y;
                        ctx.stone_above = stone_above;
                        ctx.stone_below = y.wrapping_sub(next_ceiling_stone_y).wrapping_add(1);
                        ctx.water_height = water_height;
                        ctx.biome = None;
                        let rule = if y < ctx.min_surface_level() {
                            if !below_may_apply[(y - min_y) as usize] {
                                continue;
                            }
                            &self.rule_below
                        } else {
                            &self.rule
                        };
                        if let Some(state) = ctx.apply(rule) {
                            chunk.blocks[index(y, col)] = state;
                        }
                    }
                }
                if let Some(frozen) = &self.frozen_ocean
                    && (surface_biome == frozen.frozen_ocean
                        || surface_biome == frozen.deep_frozen_ocean)
                {
                    let min_surface_level = ctx.min_surface_level();
                    self.frozen_ocean_extension(
                        frozen,
                        surface_biome,
                        chunk,
                        col,
                        (wx, wz),
                        (min_surface_level, starting_height),
                    );
                }
            }
        }
        heights
    }

    fn new_ctx<'a, E: SurfaceEnv + ?Sized>(
        &'a self,
        env: &'a mut E,
        min_gen_y: i32,
        gen_depth: i32,
    ) -> Ctx<'a, E> {
        Ctx {
            sys: self,
            env,
            min_gen_y,
            gen_depth,
            col_stamp: 0,
            x: 0,
            y: 0,
            z: 0,
            gradient_x: 0,
            gradient_z: 0,
            surface_depth: 0,
            stone_above: 0,
            stone_below: 0,
            water_height: i32::MIN,
            secondary: None,
            min_surface_level: None,
            biome: None,
            quart_jitter_key: (i32::MIN, i32::MIN, i32::MIN),
            quart_jitter: [[0.0; 3]; 8],
            jitter_memo: None,
            uniform_cell: None,
            noise_2d: vec![(i32::MIN, 0.0); self.noises.len()],
            noise_3d: vec![(i64::MIN, 0.0); self.noises.len()],
        }
    }

    /// `MaterialSystem.topMaterial`: the state the rules give the block at `(x, y, z)` when it is
    /// the top of its column (used to re-grass dirt that a carver exposes). `heights` are the
    /// `WORLD_SURFACE_WG` heights `build_surface` returned.
    #[allow(clippy::too_many_arguments)]
    pub fn top_material<E: SurfaceEnv + ?Sized>(
        &self,
        env: &mut E,
        chunk: &ChunkColumns<'_>,
        heights: &[i32; 256],
        lx: usize,
        lz: usize,
        y: i32,
        under_fluid: bool,
    ) -> Option<u16> {
        let mut ctx = self.new_ctx(env, chunk.min_gen_y, chunk.gen_depth);
        ctx.x = chunk.chunk_x * 16 + lx as i32;
        ctx.z = chunk.chunk_z * 16 + lz as i32;
        ctx.gradient_x =
            heights[lz * 16 + (lx + 1).min(15)] - heights[lz * 16 + lx.saturating_sub(1)];
        ctx.gradient_z =
            heights[(lz + 1).min(15) * 16 + lx] - heights[lz.saturating_sub(1) * 16 + lx];
        ctx.surface_depth = self.surface_depth(ctx.x, ctx.z);
        ctx.y = y;
        ctx.stone_above = 1;
        ctx.stone_below = 1;
        ctx.water_height = if under_fluid { y + 1 } else { i32::MIN };
        ctx.apply(&self.rule)
    }

    /// `MaterialSystem.erodedBadlandsExtension`: the pillars of the eroded badlands.
    /// `MaterialSystem.frozenOceanExtension`: icebergs of packed ice and snow.
    fn frozen_ocean_extension(
        &self,
        frozen: &FrozenOcean,
        biome: u32,
        chunk: &mut ChunkColumns<'_>,
        col: usize,
        (x, z): (i32, i32),
        (min_surface_level, height): (i32, i32),
    ) {
        let (fx, fz) = (f64::from(x), f64::from(z));
        let sea = self.sea_level;
        let surface = f64::from(frozen.surface.get_value(fx, 0.0, fz) as f32) * 8.25;
        let pillar = f64::from(frozen.pillar.get_value(fx * 1.28, 0.0, fz * 1.28) as f32 * 15.0);
        let d = surface.abs().min(pillar);
        if d <= 1.8 {
            return;
        }
        let roof =
            (f64::from(frozen.pillar_roof.get_value(fx * 1.17, 0.0, fz * 1.17) as f32) * 1.5).abs();
        let mut e = (d * d * 1.2).min((roof * 40.0).ceil() + 14.0);
        if self.temperature.at(biome, x, sea, z) > 0.1 {
            e -= 2.0;
        }
        if e <= 2.0 {
            return;
        }
        let i = f64::from(sea) - e - 7.0;
        let e = e + f64::from(sea);
        let mut random = self.noise_random.at(x, 0, z);
        let j = 2 + random.next_int(4);
        let k = sea + 18 + random.next_int(10);
        let mut l = 0;
        let (min_y, max_y) = (chunk.min_y, chunk.min_y + chunk.height - 1);
        let mut y = height.max(e as i32 + 1);
        while y >= min_surface_level {
            let in_range = (min_y..=max_y).contains(&y);
            let block = if in_range {
                chunk.blocks[((y - min_y) as usize) * 256 + col]
            } else {
                self.states.air
            };
            let place = if block == self.states.air && y < e as i32 {
                random.next_f64() > 0.01
            } else {
                false
            } || (block == self.states.water
                && y > i as i32
                && y < sea
                && i != 0.0
                && random.next_f64() > 0.15);
            if place {
                let state = if l <= j && y > k {
                    l += 1;
                    frozen.snow_block
                } else {
                    frozen.packed_ice
                };
                if in_range {
                    chunk.blocks[((y - min_y) as usize) * 256 + col] = state;
                }
            }
            y -= 1;
        }
    }

    fn eroded_badlands_extension(
        &self,
        chunk: &mut ChunkColumns<'_>,
        col: usize,
        x: i32,
        z: i32,
        height: i32,
    ) {
        let Some(n) = &self.badlands else {
            return;
        };
        let (fx, fz) = (f64::from(x), f64::from(z));
        let pillar_buffer = (n.surface.get_value(fx, 0.0, fz) * 8.25)
            .abs()
            .min(f64::from(
                n.pillar.get_value(fx * 0.2, 0.0, fz * 0.2) as f32 * 15.0,
            ));
        if pillar_buffer <= 0.0 {
            return;
        }
        let pillar_floor = (n.pillar_roof.get_value(fx * 0.75, 0.0, fz * 0.75) * 1.5).abs();
        let top =
            64.0 + (pillar_buffer * pillar_buffer * 2.5).min((pillar_floor * 50.0).ceil() + 24.0);
        let start_y = floor(top);
        if height > start_y {
            return;
        }
        let (min_y, max_y) = (chunk.min_y, chunk.min_y + chunk.height - 1);
        let at = |blocks: &[u16], y: i32| {
            if y < min_y || y > max_y {
                self.states.air
            } else {
                blocks[((y - min_y) as usize) * 256 + col]
            }
        };
        let mut y = start_y;
        while y >= min_y {
            let state = at(chunk.blocks, y);
            if state == self.states.default_block {
                break;
            }
            if state == self.states.water {
                return;
            }
            y -= 1;
        }
        let mut y = start_y;
        while y >= min_y && at(chunk.blocks, y) == self.states.air {
            if y <= max_y {
                chunk.blocks[((y - min_y) as usize) * 256 + col] = self.states.default_block;
            }
            y -= 1;
        }
    }
}

/// `Math.round(float)`.
fn round_f32(v: f32) -> i32 {
    (f64::from(v) + 0.5).floor() as i32
}

/// `MaterialSystem.generateBands`.
fn generate_bands(random: &mut XoroshiroRandom, block_state: &dyn Fn(&str) -> u16) -> Vec<u16> {
    let terracotta = block_state("minecraft:terracotta");
    let orange = block_state("minecraft:orange_terracotta");
    let yellow = block_state("minecraft:yellow_terracotta");
    let brown = block_state("minecraft:brown_terracotta");
    let red = block_state("minecraft:red_terracotta");
    let white = block_state("minecraft:white_terracotta");
    let light_gray = block_state("minecraft:light_gray_terracotta");
    let mut bands = vec![terracotta; 192];
    let mut i = 0usize;
    while i < bands.len() {
        i += random.next_i32_bound(5) as usize + 1;
        if i < bands.len() {
            bands[i] = orange;
        }
        i += 1;
    }
    let mut make = |random: &mut XoroshiroRandom, base_width: i32, state: u16| {
        let count = random.next_i32_bound(10) + 6;
        for _ in 0..count {
            let width = base_width + random.next_i32_bound(3);
            let start = random.next_i32_bound(bands.len() as i32);
            let mut p = 0;
            while (start + p) < bands.len() as i32 && p < width {
                bands[(start + p) as usize] = state;
                p += 1;
            }
        }
    };
    make(random, 1, yellow);
    make(random, 2, brown);
    make(random, 1, red);
    let white_count = random.next_i32_bound(7) + 9;
    let mut start = 0i32;
    let mut n = 0;
    while n < white_count && (start as usize) < bands.len() {
        bands[start as usize] = white;
        if start - 1 > 0 && random.next_u64() & 1 != 0 {
            bands[(start - 1) as usize] = light_gray;
        }
        if ((start + 1) as usize) < bands.len() && random.next_u64() & 1 != 0 {
            bands[(start + 1) as usize] = light_gray;
        }
        n += 1;
        start += random.next_i32_bound(16) + 4;
    }
    bands
}

/// Loads the `material_rule` of `noise_settings/<file>.json` for a built generator.
#[allow(clippy::too_many_arguments)]
pub fn load_for_generator(
    worldgen_dir: &Path,
    noise_settings_file: &str,
    noises: &NoiseMap,
    vein_names: &[String],
    seed: u64,
    sea_level: i32,
    biome_id: &dyn Fn(&str) -> u32,
    block_state: &dyn Fn(&str) -> u16,
    states: SurfaceStates,
) -> Option<MaterialSystem> {
    let settings =
        read_json(&worldgen_dir.join(format!("noise_settings/{noise_settings_file}.json")))?;
    let resolver = Resolver {
        worldgen_dir,
        biome_id,
        block_state,
        noises,
        vein_names,
        seed,
        legacy_random: settings["legacy_random_source"].as_bool().unwrap_or(false),
        sea_level,
        states,
    };
    MaterialSystem::load(&settings["material_rule"], &resolver)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model(base: f32, frozen: bool) -> TemperatureModel {
        let mut layers = LegacyRandom::new(3456);
        let mut layer = |f: f64, a: f32| (SimplexNoise::new(&mut layers), f, a);
        TemperatureModel {
            frost: [
                layer(1.0, 0.142_857_15),
                layer(0.5, 0.285_714_3),
                layer(0.25, 0.571_428_6),
            ],
            info: SimplexNoise::new(&mut LegacyRandom::new(2345)),
            height_noise: SimplexNoise::new(&mut LegacyRandom::new(1234)),
            biomes: [(1, (base, frozen))].into_iter().collect(),
            sea_level: 63,
        }
    }

    struct StubEnv {
        open_vein_heights: std::ops::Range<i32>,
    }

    impl SurfaceEnv for StubEnv {
        fn noise_biome(&mut self, _: i32, _: i32, _: i32) -> u32 {
            0
        }
        fn preliminary_surface(&mut self, _: i32, _: i32) -> f32 {
            0.0
        }
        fn vein_may_apply(&mut self, _vein: usize, y: i32) -> bool {
            self.open_vein_heights.contains(&y)
        }
    }

    fn vein_rule() -> Rule {
        Rule::OreVein(OreVein {
            vein: 0,
            ore: 1,
            raw_ore: 2,
            filler: 3,
            raw_ore_chance: 0.02,
        })
    }

    fn floor_gradient(then: Rule) -> Rule {
        Rule::Condition(
            Cond::Gradient {
                random: 0,
                true_at: Anchor::AboveBottom(0),
                false_at: Anchor::AboveBottom(5),
            },
            Box::new(then),
        )
    }

    #[test]
    fn pruning_drops_exactly_the_above_surface_branches() {
        let rule = Rule::Sequence(vec![
            floor_gradient(Rule::Block(1)),
            vein_rule(),
            Rule::Condition(Cond::AbovePreliminarySurface, Box::new(Rule::Block(2))),
            Rule::Condition(
                Cond::Steep,
                Box::new(Rule::Sequence(vec![
                    Rule::Condition(Cond::AbovePreliminarySurface, Box::new(Rule::Block(3))),
                    Rule::Block(4),
                ])),
            ),
            Rule::Condition(
                Cond::Not(Box::new(Cond::AbovePreliminarySurface)),
                Box::new(Rule::Block(5)),
            ),
        ]);
        let pruned = prune_above_surface(&rule).expect("rules remain");
        let Rule::Sequence(items) = pruned else {
            panic!("a sequence stays a sequence");
        };
        assert_eq!(items.len(), 4);
        assert!(matches!(
            items[0],
            Rule::Condition(Cond::Gradient { .. }, _)
        ));
        assert!(matches!(items[1], Rule::OreVein(_)));
        let Rule::Condition(Cond::Steep, inner) = &items[2] else {
            panic!("steep branch kept");
        };
        let Rule::Sequence(inner) = inner.as_ref() else {
            panic!("inner sequence kept");
        };
        assert!(matches!(inner.as_slice(), [Rule::Block(4)]));
        // A `not(above_preliminary_surface)` is evaluated, never assumed.
        assert!(matches!(items[3], Rule::Condition(Cond::Not(_), _)));
        let only_surface = Rule::Condition(Cond::AbovePreliminarySurface, Box::new(Rule::Block(9)));
        assert!(prune_above_surface(&only_surface).is_none());
    }

    #[test]
    fn rule_may_apply_closes_past_gradients_and_closed_veins() {
        let rule = Rule::Sequence(vec![floor_gradient(Rule::Block(1)), vein_rule()]);
        let mut env = StubEnv {
            open_vein_heights: -20..-10,
        };
        let anchors = (-64, 384);
        // Bedrock band -64..-59 (the gradient is false from -59 up).
        assert!(rule_may_apply(&rule, -64, anchors, &mut env));
        assert!(rule_may_apply(&rule, -60, anchors, &mut env));
        assert!(!rule_may_apply(&rule, -59, anchors, &mut env));
        assert!(!rule_may_apply(&rule, -30, anchors, &mut env));
        // The vein is open here.
        assert!(rule_may_apply(&rule, -15, anchors, &mut env));
        assert!(!rule_may_apply(&rule, -9, anchors, &mut env));
        // Unconditional blocks and unknown conditions stay possible.
        let block = Rule::Condition(Cond::Steep, Box::new(Rule::Block(1)));
        assert!(rule_may_apply(&block, 200, anchors, &mut env));
        // A biome condition in front of a closed gradient still has to be evaluated: its biome
        // lookup moves the biome tree's `lastResult` hint.
        let biome_first = Rule::Condition(
            Cond::Biome(BiomeSet::from_ids(vec![1])),
            Box::new(floor_gradient(Rule::Block(1))),
        );
        assert!(rule_may_apply(&biome_first, 100, anchors, &mut env));
        let hidden = Rule::Condition(
            Cond::Not(Box::new(Cond::Temperature)),
            Box::new(floor_gradient(Rule::Block(1))),
        );
        assert!(rule_may_apply(&hidden, 100, anchors, &mut env));
    }

    #[test]
    fn jitter_memo_returns_corner_fiddle_for_every_corner() {
        let seed = obfuscate_seed(777);
        let mut memo = JitterMemo::new(-5, -17, 12, 20);
        for _ in 0..2 {
            for x in -9..4 {
                for y in -20..8 {
                    for z in 9..22 {
                        let want = corner_fiddle(seed, x, y, z);
                        let got = memo.corner(seed, x, y, z);
                        assert_eq!(want.map(f64::to_bits), got.map(f64::to_bits), "{x} {y} {z}");
                    }
                }
            }
        }
    }

    #[test]
    fn temperature_drops_with_height_above_the_snow_line_only() {
        let m = model(0.2, false);
        assert_eq!(m.at(1, 10, 63, 10), 0.2);
        assert_eq!(m.at(1, 10, 79, 10), 0.2);
        assert!(m.at(1, 10, 300, 10) < m.at(1, 10, 100, 10));
        assert!(
            m.at(1, 10, 300, 10) < 0.15,
            "high peaks are cold enough to snow"
        );
    }

    #[test]
    fn the_frozen_modifier_only_ever_returns_the_base_or_one_fifth() {
        let m = model(0.0, true);
        for i in 0..200 {
            let t = m.at(1, i * 37, 63, i * 91);
            assert!(t == 0.0 || t == 0.2, "{t}");
        }
    }

    #[test]
    fn obfuscated_seed_is_sha256_of_the_little_endian_seed() {
        // Guava's `Hashing.sha256().hashLong(0).asLong()` is the first eight digest bytes,
        // little-endian: SHA-256 of eight zero bytes starts af 55 67 ce 0e a0 ee d7... .
        let digest = Sha256::digest([0u8; 8]);
        assert_eq!(
            i64::from_le_bytes(digest[0..8].try_into().unwrap()),
            obfuscate_seed(0)
        );
    }

    #[test]
    fn anchors_resolve_against_the_generation_range() {
        assert_eq!(Anchor::AboveBottom(5).resolve(-64, 384), -59);
        assert_eq!(Anchor::BelowTop(5).resolve(0, 128), 122);
        assert_eq!(Anchor::Absolute(31).resolve(0, 128), 31);
    }

    #[test]
    fn java_rounding_goes_half_up() {
        assert_eq!(round_f32(0.5), 1);
        assert_eq!(round_f32(-0.5), 0);
        assert_eq!(round_f32(-1.6), -2);
    }

    struct FlatEnv;

    impl SurfaceEnv for FlatEnv {
        fn noise_biome(&mut self, _: i32, _: i32, _: i32) -> u32 {
            0
        }
        fn preliminary_surface(&mut self, _: i32, _: i32) -> f32 {
            0.0
        }
    }

    fn system(rule: serde_json::Value) -> MaterialSystem {
        let mut noises = NoiseMap::new();
        for name in ["minecraft:surface", "minecraft:surface_secondary"] {
            let mut rng = XoroshiroRandom::from_seed(5);
            noises.insert(
                name.to_string(),
                Arc::new(NormalNoise::new(&mut rng, -6, &[1.0])),
            );
        }
        let resolver = Resolver {
            worldgen_dir: Path::new("/nonexistent"),
            biome_id: &|_| 7,
            block_state: &|name| if name == "minecraft:bedrock" { 9 } else { 3 },
            vein_names: &[],
            noises: &noises,
            seed: 1,
            legacy_random: false,
            sea_level: 63,
            states: SurfaceStates {
                air: 0,
                water: 100,
                lava: 101,
                default_block: 1,
            },
        };
        MaterialSystem::load(&rule, &resolver).expect("rule compiles")
    }

    fn run(system: &MaterialSystem, solid_top: i32) -> Vec<u16> {
        let mut blocks = vec![0u16; 16 * 256];
        for y in 0..solid_top {
            blocks[y as usize * 256..(y as usize + 1) * 256].fill(1);
        }
        system.build_surface(
            &mut FlatEnv,
            &mut ChunkColumns {
                blocks: &mut blocks,
                chunk_x: 0,
                chunk_z: 0,
                min_y: 0,
                height: 16,
                min_gen_y: 0,
                gen_depth: 16,
            },
        );
        (0..16).map(|y| blocks[y * 256]).collect()
    }

    #[test]
    fn the_top_layer_rule_replaces_only_the_first_block_below_air() {
        let rule = serde_json::json!({
            "type": "minecraft:sequence",
            "sequence": [
                {"type": "minecraft:condition",
                 "if_true": {"type": "minecraft:stone_depth", "offset": 0, "add_surface_depth": false,
                             "secondary_depth_range": 0, "surface_type": "floor"},
                 "then_run": {"type": "minecraft:block", "result_state": "minecraft:stone"}},
            ]
        });
        let column = run(&system(rule), 10);
        assert_eq!(
            column[9], 3,
            "the topmost solid block takes the rule's state"
        );
        assert!(
            column[..9].iter().all(|&b| b == 1),
            "deeper blocks stay untouched"
        );
        assert!(column[10..].iter().all(|&b| b == 0));
    }

    #[test]
    fn bedrock_gradient_fills_the_floor_and_fades_out() {
        let rule = serde_json::json!({
            "type": "minecraft:condition",
            "if_true": {"type": "minecraft:vertical_gradient", "random_name": "minecraft:bedrock_floor",
                        "true_at_and_below": {"above_bottom": 0}, "false_at_and_above": {"above_bottom": 5}},
            "then_run": {"type": "minecraft:block", "result_state": "minecraft:bedrock"}
        });
        let column = run(&system(rule), 12);
        assert_eq!(column[0], 9, "the lowest layer is always bedrock");
        assert!(
            column[5..12].iter().all(|&b| b == 1),
            "no bedrock from the fifth layer up"
        );
    }

    #[test]
    fn water_conditions_ignore_dry_columns() {
        // A column with no fluid has `waterHeight == MIN`, so a `water` condition always holds.
        let rule = serde_json::json!({
            "type": "minecraft:condition",
            "if_true": {"type": "minecraft:water", "offset": 0, "surface_depth_multiplier": 0, "add_stone_depth": false},
            "then_run": {"type": "minecraft:block", "result_state": "minecraft:stone"}
        });
        let column = run(&system(rule), 4);
        assert!(column[..4].iter().all(|&b| b == 3));
        assert!(column[4..].iter().all(|&b| b == 0));
    }

    #[test]
    fn the_biome_zoom_is_deterministic_and_picks_a_neighbouring_quart() {
        struct Quarts(Vec<(i32, i32, i32)>);
        impl SurfaceEnv for Quarts {
            fn noise_biome(&mut self, x: i32, y: i32, z: i32) -> u32 {
                self.0.push((x, y, z));
                0
            }
            fn preliminary_surface(&mut self, _: i32, _: i32) -> f32 {
                0.0
            }
        }
        let sys = system(
            serde_json::json!({"type": "minecraft:block", "result_state": "minecraft:stone"}),
        );
        let mut env = Quarts(Vec::new());
        sys.biome_at(&mut env, 21, 70, -9);
        sys.biome_at(&mut env, 21, 70, -9);
        assert_eq!(env.0[0], env.0[1]);
        let (x, y, z) = env.0[0];
        assert!((4..=6).contains(&x) && (16..=18).contains(&y) && (-4..=-2).contains(&z));
    }
}
