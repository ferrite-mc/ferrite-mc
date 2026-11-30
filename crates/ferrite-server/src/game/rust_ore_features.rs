//! The vanilla `underground_ores` decoration step: `FeatureSorter` indices, the placed-feature
//! modifiers (`count`, `in_square`, `height_range`, `biome`, `rarity_filter`) and `OreFeature`,
//! with the decoration seeding of `ChunkGenerator.applyBiomeDecoration`.
//!
//! A vein that starts in a chunk may reach one chunk further, so a chunk receives the veins of
//! its 3x3 neighbourhood. A vein is replayed on the neighbours' terrain (before their own
//! features) so `discard_chance_on_air_exposure` draws the same numbers; veins of other chunks
//! that reached a neighbour first are not seen.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;

use ferrite_worldgen::random::XoroshiroRandom;
use serde_json::Value;

/// `GenerationStep.Decoration.UNDERGROUND_ORES`.
const STEP: usize = 6;

/// What the features read from the world around the chunk.
pub(super) trait Host {
    /// `Heightmap.Types.OCEAN_FLOOR_WG` of a column: the first free y.
    fn ocean_floor(&self, x: i32, z: i32) -> i32;
    /// The terrain block of a position outside the chunk being written, if known.
    fn block(&self, x: i32, y: i32, z: i32) -> Option<u16>;
    /// The biome name at a block position.
    fn biome(&self, x: i32, y: i32, z: i32) -> String;
}

enum IntProvider {
    Constant(i32),
    Uniform(i32, i32),
}

enum Anchor {
    Absolute(i32),
    AboveBottom(i32),
    BelowTop(i32),
}

impl Anchor {
    fn resolve(&self, min_y: i32, depth: i32) -> i32 {
        match *self {
            Anchor::Absolute(y) => y,
            Anchor::AboveBottom(offset) => min_y + offset,
            Anchor::BelowTop(offset) => depth - 1 + min_y - offset,
        }
    }
}

enum Height {
    Uniform(Anchor, Anchor),
    Trapezoid(Anchor, Anchor, i32),
}

enum Modifier {
    Count(IntProvider),
    InSquare,
    HeightRange(Height),
    Biome,
    Rarity(i32),
}

enum Rule {
    AnyOf(Vec<Rule>),
    AllOf(Vec<Rule>),
    Not(Box<Rule>),
    Tag(Arc<HashSet<String>>),
    Height(i32, i32),
}

struct Target {
    state: u16,
    rule: Rule,
}

struct Ore {
    size: i32,
    discard: f32,
    targets: Vec<Target>,
}

struct Entry {
    /// The index in the step's sorted feature list: it seeds the feature's random.
    index: usize,
    modifiers: Vec<Modifier>,
    ore: Ore,
    /// The biomes with this feature; `None` when every biome of the dimension has it.
    biomes: Option<HashSet<String>>,
}

/// The ore features of the overworld's `underground_ores` step, in vanilla order.
pub(super) struct OreFeatures {
    entries: Vec<Entry>,
}

fn read_json(path: &Path) -> Option<Value> {
    serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
}

fn int_provider(value: &Value) -> Option<IntProvider> {
    if let Some(n) = value.as_i64() {
        return Some(IntProvider::Constant(n as i32));
    }
    match value["type"].as_str()?.trim_start_matches("minecraft:") {
        "constant" => Some(IntProvider::Constant(value["value"].as_i64()? as i32)),
        "uniform" => Some(IntProvider::Uniform(
            value["min_inclusive"].as_i64()? as i32,
            value["max_inclusive"].as_i64()? as i32,
        )),
        _ => None,
    }
}

fn anchor(value: &Value) -> Option<Anchor> {
    if let Some(y) = value["absolute"].as_i64() {
        return Some(Anchor::Absolute(y as i32));
    }
    if let Some(y) = value["above_bottom"].as_i64() {
        return Some(Anchor::AboveBottom(y as i32));
    }
    value["below_top"]
        .as_i64()
        .map(|y| Anchor::BelowTop(y as i32))
}

fn modifier(value: &Value) -> Option<Modifier> {
    match value["type"].as_str()?.trim_start_matches("minecraft:") {
        "count" => Some(Modifier::Count(int_provider(&value["count"])?)),
        "in_square" => Some(Modifier::InSquare),
        "biome" => Some(Modifier::Biome),
        "rarity_filter" => Some(Modifier::Rarity(value["chance"].as_i64()? as i32)),
        "height_range" => {
            let h = &value["height"];
            let min = anchor(&h["min_inclusive"])?;
            let max = anchor(&h["max_inclusive"])?;
            match h["type"].as_str()?.trim_start_matches("minecraft:") {
                "uniform" => Some(Modifier::HeightRange(Height::Uniform(min, max))),
                "trapezoid" => Some(Modifier::HeightRange(Height::Trapezoid(
                    min,
                    max,
                    h["plateau"].as_i64().unwrap_or(0) as i32,
                ))),
                _ => None,
            }
        }
        _ => None,
    }
}

fn rule(value: &Value) -> Option<Rule> {
    let list =
        |key: &str| -> Option<Vec<Rule>> { value[key].as_array()?.iter().map(rule).collect() };
    match value["predicate_type"]
        .as_str()?
        .trim_start_matches("minecraft:")
    {
        "any_of" => Some(Rule::AnyOf(list("rules")?)),
        "all_of" => Some(Rule::AllOf(list("rules")?)),
        "not" => Some(Rule::Not(Box::new(rule(&value["rule"])?))),
        "tag_match" => Some(Rule::Tag(crate::game::block_tags::members(
            value["tag"].as_str()?,
        )?)),
        "height_match" => Some(Rule::Height(
            value["min_inclusive"].as_i64()? as i32,
            value["max_inclusive"].as_i64()? as i32,
        )),
        _ => None,
    }
}

fn ore(value: &Value) -> Option<Ore> {
    if value["type"].as_str()? != "minecraft:ore" {
        return None;
    }
    let targets = value["targets"]
        .as_array()?
        .iter()
        .map(|t| {
            Some(Target {
                state: super::structure_blocks::parse_state_json(&t["state"])?,
                rule: rule(&t["target"])?,
            })
        })
        .collect::<Option<Vec<_>>>()?;
    Some(Ore {
        size: value["size"].as_i64()? as i32,
        discard: value["discard_chance_on_air_exposure"]
            .as_f64()
            .unwrap_or(0.0) as f32,
        targets,
    })
}

type Node = (usize, usize);

fn visit(
    edges: &BTreeMap<Node, BTreeSet<Node>>,
    discovered: &mut BTreeSet<Node>,
    visiting: &mut BTreeSet<Node>,
    out: &mut Vec<Node>,
    current: Node,
) -> bool {
    if discovered.contains(&current) {
        return false;
    }
    if visiting.contains(&current) {
        return true;
    }
    visiting.insert(current);
    if let Some(next) = edges.get(&current) {
        for &n in next {
            if visit(edges, discovered, visiting, out, n) {
                return true;
            }
        }
    }
    visiting.remove(&current);
    discovered.insert(current);
    out.push(current);
    false
}

/// The features of one step in vanilla order, and the biomes each one belongs to.
type StepFeatures = (Vec<String>, HashMap<String, HashSet<String>>);

/// `FeatureSorter.buildFeaturesPerStep` for `biomes` (in biome-source order).
pub(super) fn sorted_step(
    data_root: &Path,
    biomes: &[String],
    step: usize,
) -> Option<StepFeatures> {
    let mut index: HashMap<String, usize> = HashMap::new();
    let mut names: Vec<String> = Vec::new();
    let mut edges: BTreeMap<Node, BTreeSet<Node>> = BTreeMap::new();
    let mut membership: HashMap<String, HashSet<String>> = HashMap::new();
    for biome in biomes {
        let short = biome.strip_prefix("minecraft:").unwrap_or(biome);
        let json = read_json(&data_root.join(format!("worldgen/biome/{short}.json")))?;
        let mut list: Vec<Node> = Vec::new();
        for (s, features) in json["features"].as_array()?.iter().enumerate() {
            for feature in features.as_array()? {
                let name = feature.as_str()?.to_owned();
                let next = names.len();
                let id = *index.entry(name.clone()).or_insert_with(|| {
                    names.push(name.clone());
                    next
                });
                if s == step {
                    membership.entry(name).or_default().insert(biome.clone());
                }
                list.push((s, id));
            }
        }
        for (i, node) in list.iter().enumerate() {
            let set = edges.entry(*node).or_default();
            if let Some(next) = list.get(i + 1) {
                set.insert(*next);
            }
        }
    }
    let mut discovered = BTreeSet::new();
    let mut visiting = BTreeSet::new();
    let mut sorted = Vec::new();
    for &node in edges.keys() {
        if discovered.contains(&node) {
            continue;
        }
        if visit(&edges, &mut discovered, &mut visiting, &mut sorted, node) {
            return None;
        }
    }
    sorted.reverse();
    let features = sorted
        .into_iter()
        .filter(|(s, _)| *s == step)
        .map(|(_, id)| names[id].clone())
        .collect();
    Some((features, membership))
}

/// `WorldgenRandom` over a xoroshiro source: vanilla builds every draw on `next(bits)` (the high
/// bits of one xoroshiro `nextLong`), the legacy bit-random way, not on xoroshiro's own methods.
pub(super) struct WorldgenRandom(XoroshiroRandom);

impl WorldgenRandom {
    fn new(seed: u64) -> Self {
        Self(XoroshiroRandom::from_seed(seed))
    }

    fn next(&mut self, bits: u32) -> i32 {
        (self.0.next_u64() >> (64 - bits)) as i32
    }

    pub(super) fn next_i64(&mut self) -> i64 {
        let upper = self.next(32);
        let lower = self.next(32);
        (i64::from(upper) << 32).wrapping_add(i64::from(lower))
    }

    pub(super) fn next_i32_bound(&mut self, bound: i32) -> i32 {
        if bound & (bound - 1) == 0 {
            return ((i64::from(bound) * i64::from(self.next(31))) >> 31) as i32;
        }
        loop {
            let sample = self.next(31);
            let modulo = sample % bound;
            if sample.wrapping_sub(modulo).wrapping_add(bound - 1) >= 0 {
                return modulo;
            }
        }
    }

    pub(super) fn next_f32(&mut self) -> f32 {
        self.next(24) as f32 * 5.960_464_5e-8
    }

    pub(super) fn next_f64(&mut self) -> f64 {
        let upper = i64::from(self.next(26));
        let lower = i64::from(self.next(27));
        ((upper << 27) + lower) as f64 * 1.110_223_024_625_156_5e-16
    }
}

/// `WorldgenRandom.setDecorationSeed` then `setFeatureSeed(.., index, step)`.
pub(super) fn decoration_random(
    world_seed: u64,
    chunk_x: i32,
    chunk_z: i32,
    index: i64,
    step: i64,
) -> WorldgenRandom {
    let mut random = WorldgenRandom::new(world_seed);
    let x_scale = random.next_i64() | 1;
    let z_scale = random.next_i64() | 1;
    let decoration = (i64::from(chunk_x) * 16)
        .wrapping_mul(x_scale)
        .wrapping_add((i64::from(chunk_z) * 16).wrapping_mul(z_scale))
        ^ world_seed as i64;
    WorldgenRandom::new(decoration.wrapping_add(index).wrapping_add(10_000 * step) as u64)
}

fn between(random: &mut WorldgenRandom, min: i32, max: i32) -> i32 {
    random.next_i32_bound(max - min + 1) + min
}

/// `Mth.sin(double)`: the 65536-entry table, not the exact sine.
fn sin_table(value: f64) -> f32 {
    thread_local! {
        static TABLE: Vec<f32> = (0..65536)
            .map(|i| (f64::from(i) / 10430.378350470453).sin() as f32)
            .collect();
    }
    TABLE.with(|t| t[((value * 10430.378350470453) as i64 & 0xFFFF) as usize])
}

fn floor(v: f64) -> i32 {
    v.floor() as i32
}

impl OreFeatures {
    /// Loads the step from `data_root` (`vanilla/<version>/generated/data/minecraft`) with the
    /// overworld biome order of the multi-noise `report`.
    pub(super) fn load(data_root: &Path, report: &Path) -> Option<Self> {
        let parameters = read_json(report)?;
        let mut biomes: Vec<String> = Vec::new();
        for item in parameters["biomes"].as_array()? {
            let name = item["biome"].as_str()?.to_owned();
            if !biomes.contains(&name) {
                biomes.push(name);
            }
        }
        let (order, membership) = sorted_step(data_root, &biomes, STEP)?;
        let mut entries = Vec::new();
        for (index, name) in order.iter().enumerate() {
            let short = name.strip_prefix("minecraft:").unwrap_or(name);
            let Some(placed) =
                read_json(&data_root.join(format!("worldgen/placed_feature/{short}.json")))
            else {
                continue;
            };
            let configured = match &placed["feature"] {
                Value::String(id) => read_json(&data_root.join(format!(
                    "worldgen/feature/{}.json",
                    id.strip_prefix("minecraft:").unwrap_or(id)
                ))),
                inline => Some(inline.clone()),
            };
            let Some(ore) = configured.as_ref().and_then(ore) else {
                continue;
            };
            let Some(modifiers) = placed["placement"]
                .as_array()
                .and_then(|list| list.iter().map(modifier).collect::<Option<Vec<_>>>())
            else {
                continue;
            };
            let have = membership.get(name).cloned().unwrap_or_default();
            let have = (have.len() < biomes.len()).then_some(have);
            entries.push(Entry {
                index,
                modifiers,
                ore,
                biomes: have,
            });
        }
        (!entries.is_empty()).then_some(Self { entries })
    }

    /// Places the veins of the 3x3 chunks around `chunk` into its `blocks` (`min_y` is the lowest
    /// block, `depth` the world height).
    pub(super) fn apply(
        &self,
        seed: u64,
        chunk: (i32, i32),
        min_y: i32,
        depth: i32,
        blocks: &mut [u16],
        host: &dyn Host,
    ) {
        let mut scratch = Scratch::default();
        for oz in chunk.1 - 1..=chunk.1 + 1 {
            for ox in chunk.0 - 1..=chunk.0 + 1 {
                for entry in &self.entries {
                    let mut random =
                        decoration_random(seed, ox, oz, entry.index as i64, STEP as i64);
                    let mut world = World {
                        chunk,
                        min_y,
                        depth,
                        blocks: &mut *blocks,
                        host,
                        scratch: &mut scratch,
                    };
                    world.run(entry, &mut random, 0, [ox * 16, min_y, oz * 16]);
                }
            }
        }
    }
}

#[derive(Default)]
struct Scratch {
    tested: Vec<u64>,
}

struct World<'a> {
    chunk: (i32, i32),
    min_y: i32,
    depth: i32,
    blocks: &'a mut [u16],
    host: &'a dyn Host,
    scratch: &'a mut Scratch,
}

impl World<'_> {
    /// The depth-first walk of `FeaturePlacer.place` through the modifiers.
    fn run(&mut self, entry: &Entry, random: &mut WorldgenRandom, at: usize, pos: [i32; 3]) {
        let Some(modifier) = entry.modifiers.get(at) else {
            self.place_ore(&entry.ore, random, pos);
            return;
        };
        match modifier {
            Modifier::Count(count) => {
                let n = match *count {
                    IntProvider::Constant(n) => n,
                    IntProvider::Uniform(lo, hi) => between(random, lo, hi),
                };
                for _ in 0..n.max(0) {
                    self.run(entry, random, at + 1, pos);
                }
            }
            Modifier::InSquare => {
                let x = random.next_i32_bound(16) + pos[0];
                let z = random.next_i32_bound(16) + pos[2];
                self.run(entry, random, at + 1, [x, pos[1], z]);
            }
            Modifier::HeightRange(height) => {
                let (lo, hi) = match height {
                    Height::Uniform(lo, hi) | Height::Trapezoid(lo, hi, _) => (lo, hi),
                };
                let (min, max) = (
                    lo.resolve(self.min_y, self.depth),
                    hi.resolve(self.min_y, self.depth),
                );
                let y = if min > max {
                    min
                } else {
                    match height {
                        Height::Uniform(..) => between(random, min, max),
                        Height::Trapezoid(_, _, plateau) => {
                            let range = max - min;
                            if *plateau >= range {
                                between(random, min, max)
                            } else {
                                let start = (range - plateau) / 2;
                                let end = range - start;
                                min + between(random, 0, end) + between(random, 0, start)
                            }
                        }
                    }
                };
                self.run(entry, random, at + 1, [pos[0], y, pos[2]]);
            }
            Modifier::Biome => {
                let keep = match &entry.biomes {
                    None => true,
                    Some(set) => set.contains(&self.host.biome(pos[0], pos[1], pos[2])),
                };
                if keep {
                    self.run(entry, random, at + 1, pos);
                }
            }
            Modifier::Rarity(chance) => {
                if random.next_f32() < 1.0 / *chance as f32 {
                    self.run(entry, random, at + 1, pos);
                }
            }
        }
    }

    fn index(&self, x: i32, y: i32, z: i32) -> Option<usize> {
        let (lx, lz) = (x - self.chunk.0 * 16, z - self.chunk.1 * 16);
        let height = (self.blocks.len() / 256) as i32;
        if !(0..16).contains(&lx)
            || !(0..16).contains(&lz)
            || y < self.min_y
            || y >= self.min_y + height
        {
            return None;
        }
        Some((y - self.min_y) as usize * 256 + lz as usize * 16 + lx as usize)
    }

    fn rule_matches(&self, rule: &Rule, state: u16, y: i32) -> bool {
        match rule {
            Rule::AnyOf(rules) => rules.iter().any(|r| self.rule_matches(r, state, y)),
            Rule::AllOf(rules) => rules.iter().all(|r| self.rule_matches(r, state, y)),
            Rule::Not(inner) => !self.rule_matches(inner, state, y),
            Rule::Tag(set) => {
                ferrite_data::blocks::state(state).is_some_and(|(name, _)| set.contains(name))
            }
            Rule::Height(min, max) => (*min..=*max).contains(&y),
        }
    }

    /// The block at a position: the chunk being written, else its neighbours' terrain.
    fn block_at(&self, x: i32, y: i32, z: i32) -> Option<u16> {
        match self.index(x, y, z) {
            Some(i) => Some(self.blocks[i]),
            None => self.host.block(x, y, z),
        }
    }

    fn is_air(&self, x: i32, y: i32, z: i32) -> bool {
        self.block_at(x, y, z).is_some_and(|b| {
            ferrite_data::blocks::state(b).is_some_and(|(name, _)| {
                matches!(
                    name,
                    "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air"
                )
            })
        })
    }

    /// `OreFeature.place`.
    fn place_ore(&mut self, ore: &Ore, random: &mut WorldgenRandom, origin: [i32; 3]) {
        let size = ore.size;
        let dir = random.next_f32() * std::f32::consts::PI;
        let spread_xy = size as f32 / 8.0;
        let max_radius = ((size as f32 / 16.0 * 2.0 + 1.0) / 2.0).ceil() as i32;
        let (sin, cos) = (f64::from(dir).sin(), f64::from(dir).cos());
        let x0 = f64::from(origin[0]) + sin * f64::from(spread_xy);
        let x1 = f64::from(origin[0]) - sin * f64::from(spread_xy);
        let z0 = f64::from(origin[2]) + cos * f64::from(spread_xy);
        let z1 = f64::from(origin[2]) - cos * f64::from(spread_xy);
        let y0 = f64::from(origin[1] + random.next_i32_bound(3) - 2);
        let y1 = f64::from(origin[1] + random.next_i32_bound(3) - 2);
        let x_start = origin[0] - spread_xy.ceil() as i32 - max_radius;
        let y_start = origin[1] - 2 - max_radius;
        let z_start = origin[2] - spread_xy.ceil() as i32 - max_radius;
        let size_xz = 2 * (spread_xy.ceil() as i32 + max_radius);
        let size_y = 2 * (2 + max_radius);
        let reachable = (x_start..=x_start + size_xz)
            .any(|x| (z_start..=z_start + size_xz).any(|z| y_start <= self.host.ocean_floor(x, z)));
        if !reachable {
            return;
        }
        self.do_place(
            ore,
            random,
            [x0, x1, z0, z1, y0, y1],
            [x_start, y_start, z_start],
            [size_xz, size_y],
        );
    }

    fn do_place(
        &mut self,
        ore: &Ore,
        random: &mut WorldgenRandom,
        line: [f64; 6],
        start: [i32; 3],
        extent: [i32; 2],
    ) {
        let [x0, x1, z0, z1, y0, y1] = line;
        let [x_start, y_start, z_start] = start;
        let [size_xz, size_y] = extent;
        let size = ore.size as usize;
        let bits = (size_xz * size_y * size_xz) as usize;
        self.scratch.tested.clear();
        self.scratch.tested.resize(bits.div_ceil(64), 0);
        let mut data = vec![0.0f64; size * 4];
        for i in 0..size {
            let step = i as f32 / size as f32;
            let s = f64::from(step);
            let xx = x0 + s * (x1 - x0);
            let yy = y0 + s * (y1 - y0);
            let zz = z0 + s * (z1 - z0);
            let ss = random.next_f64() * f64::from(ore.size) / 16.0;
            let wave = f64::from(sin_table(f64::from(std::f32::consts::PI * step)) + 1.0f32);
            let r = (wave * ss + 1.0) / 2.0;
            data[i * 4..i * 4 + 4].copy_from_slice(&[xx, yy, zz, r]);
        }
        for i1 in 0..size.saturating_sub(1) {
            if data[i1 * 4 + 3] <= 0.0 {
                continue;
            }
            for i2 in i1 + 1..size {
                if data[i2 * 4 + 3] <= 0.0 {
                    continue;
                }
                let dr = data[i1 * 4 + 3] - data[i2 * 4 + 3];
                let dx = data[i1 * 4] - data[i2 * 4];
                let dy = data[i1 * 4 + 1] - data[i2 * 4 + 1];
                let dz = data[i1 * 4 + 2] - data[i2 * 4 + 2];
                if dr * dr > dx * dx + dy * dy + dz * dz {
                    if dr > 0.0 {
                        data[i2 * 4 + 3] = -1.0;
                    } else {
                        data[i1 * 4 + 3] = -1.0;
                    }
                }
            }
        }
        let max_y = self.min_y + self.depth - 1;
        for i in 0..size {
            let r = data[i * 4 + 3];
            if r < 0.0 {
                continue;
            }
            let (xx, yy, zz) = (data[i * 4], data[i * 4 + 1], data[i * 4 + 2]);
            let x_min = floor(xx - r).max(x_start);
            let y_min = floor(yy - r).max(y_start);
            let z_min = floor(zz - r).max(z_start);
            let x_max = floor(xx + r).max(x_min);
            let y_max = floor(yy + r).max(y_min);
            let z_max = floor(zz + r).max(z_min);
            for x in x_min..=x_max {
                let xd = (f64::from(x) + 0.5 - xx) / r;
                if xd * xd >= 1.0 {
                    continue;
                }
                for y in y_min..=y_max {
                    let yd = (f64::from(y) + 0.5 - yy) / r;
                    if xd * xd + yd * yd >= 1.0 {
                        continue;
                    }
                    for z in z_min..=z_max {
                        let zd = (f64::from(z) + 0.5 - zz) / r;
                        if xd * xd + yd * yd + zd * zd >= 1.0 || y < self.min_y || y > max_y {
                            continue;
                        }
                        let bit = (x - x_start
                            + (y - y_start) * size_xz
                            + (z - z_start) * size_xz * size_y)
                            as usize;
                        let (word, mask) = (bit / 64, 1u64 << (bit % 64));
                        if self.scratch.tested[word] & mask != 0 {
                            continue;
                        }
                        self.scratch.tested[word] |= mask;
                        self.try_block(ore, random, [x, y, z]);
                    }
                }
            }
        }
    }

    fn try_block(&mut self, ore: &Ore, random: &mut WorldgenRandom, pos: [i32; 3]) {
        let [x, y, z] = pos;
        let at = self.index(x, y, z);
        // Outside the chunk being written the vein is replayed on the neighbours' terrain so the
        // random draws stay in step; only the write is dropped.
        let Some(state) = self.block_at(x, y, z) else {
            return;
        };
        for target in &ore.targets {
            if !self.rule_matches(&target.rule, state, y) {
                continue;
            }
            let skip = if ore.discard <= 0.0 {
                true
            } else if ore.discard >= 1.0 {
                false
            } else {
                random.next_f32() >= ore.discard
            };
            if !skip
                && [
                    (1, 0, 0),
                    (-1, 0, 0),
                    (0, 1, 0),
                    (0, -1, 0),
                    (0, 0, 1),
                    (0, 0, -1),
                ]
                .iter()
                .any(|(dx, dy, dz)| self.is_air(x + dx, y + dy, z + dz))
            {
                continue;
            }
            if let Some(at) = at {
                self.blocks[at] = target.state;
            }
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modifiers_and_ranges_parse_and_resolve() {
        let json: Value = serde_json::json!({"type":"minecraft:height_range","height":{"type":"minecraft:trapezoid","min_inclusive":{"above_bottom":8},"max_inclusive":{"below_top":4},"plateau":10}});
        let Some(Modifier::HeightRange(Height::Trapezoid(lo, hi, 10))) = modifier(&json) else {
            panic!("trapezoid");
        };
        assert_eq!(lo.resolve(-64, 384), -56);
        assert_eq!(hi.resolve(-64, 384), 315);
        assert!(modifier(&serde_json::json!({"type":"minecraft:heightmap"})).is_none());
    }

    #[test]
    fn decoration_seed_matches_the_stronghold_seeding() {
        let mut ours = decoration_random(777, -29, -105, 37, 4);
        let mut theirs = super::super::stronghold_blocks::feature_random(777, -29, -105, 37);
        assert_eq!(ours.next_i64(), theirs.next_i64());
    }

    #[test]
    fn the_feature_sorter_orders_the_overworld_ore_step() {
        let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vanilla/26.3/generated");
        let root = data.join("data/minecraft");
        let report = data.join("reports/biome_parameters/minecraft/overworld.json");
        if !report.exists() {
            return;
        }
        let ores = OreFeatures::load(&root, &report).expect("ore step loads");
        assert!(
            ores.entries.len() >= 25,
            "ore features: {}",
            ores.entries.len()
        );
        let indices: Vec<usize> = ores.entries.iter().map(|e| e.index).collect();
        assert!(indices.windows(2).all(|w| w[0] < w[1]));
    }
}
