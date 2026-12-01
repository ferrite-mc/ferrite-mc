//! Vanilla decoration steps as data: `FeatureSorter` indices, the placed-feature modifiers
//! (`count`, `in_square`, `height_range`, `biome`, `rarity_filter`) and the features themselves
//! (`OreFeature`, `DiskFeature`, `SpringFeature`), with the decoration seeding of
//! `ChunkGenerator.applyBiomeDecoration`.
//!
//! A vein that starts in a chunk may reach one chunk further, so a chunk receives the veins of
//! its 3x3 neighbourhood. A vein is replayed on the neighbours' terrain (before their own
//! features) so `discard_chance_on_air_exposure` draws the same numbers; veins of other chunks
//! that reached a neighbour first are not seen. A spring writes only its own block, so it is run
//! for the chunk itself only.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;

use ferrite_worldgen::random::XoroshiroRandom;
use serde_json::Value;

/// `GenerationStep.Decoration.LAKES`.
pub(super) const LAKES_STEP: usize = 1;
/// `GenerationStep.Decoration.LOCAL_MODIFICATIONS` (the amethyst geodes).
pub(super) const LOCAL_MODIFICATIONS_STEP: usize = 2;
/// `GenerationStep.Decoration.UNDERGROUND_ORES`.
pub(super) const ORE_STEP: usize = 6;
/// `GenerationStep.Decoration.FLUID_SPRINGS`.
pub(super) const SPRING_STEP: usize = 8;

/// What the features read from the world around the chunk.
pub(super) trait Host {
    /// `Heightmap.Types.OCEAN_FLOOR_WG` of a column: the first free y.
    fn ocean_floor(&self, origin: (i32, i32), x: i32, z: i32) -> i32;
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
    VeryBiasedToBottom(Anchor, Anchor, i32),
}

#[derive(Clone, Copy)]
enum HeightmapKind {
    OceanFloorWg,
    WorldSurfaceWg,
}

enum Modifier {
    Count(IntProvider),
    InSquare,
    HeightRange(Height),
    Biome,
    Rarity(i32),
    /// `heightmap` (`OCEAN_FLOOR_WG` or `WORLD_SURFACE_WG`).
    Heightmap(HeightmapKind),
    Offset([i32; 3]),
    Filter(Predicate),
    EnvironmentScan {
        /// `+1` for `up`, `-1` for `down`.
        direction: i32,
        target: Predicate,
        allowed: Option<Predicate>,
        max_steps: i32,
    },
    SurfaceRelativeThreshold {
        heightmap: HeightmapKind,
        min_inclusive: i32,
        max_inclusive: i32,
    },
}

/// A `BlockPredicate`, evaluated at a position plus its offset.
enum Predicate {
    True,
    Blocks(HashSet<String>, [i32; 3]),
    BlockTag(Arc<Vec<bool>>, [i32; 3]),
    Fluids(HashSet<String>, [i32; 3]),
    Solid([i32; 3]),
    InsideWorldBounds([i32; 3]),
    Not(Box<Predicate>),
    AnyOf(Vec<Predicate>),
    AllOf(Vec<Predicate>),
}

enum StateProvider {
    Simple(u16),
    Rules(Vec<(Predicate, u16)>, u16),
}

struct Disk {
    radius: IntProvider,
    half_height: i32,
    target: Predicate,
    provider: StateProvider,
}

/// `SpringConfiguration`: a spring block surrounded by `rock_count` valid blocks and `hole_count`
/// air blocks among its four horizontal neighbours and the block below.
struct Spring {
    rock_count: i32,
    hole_count: i32,
    requires_block_below: bool,
    valid_blocks: HashSet<String>,
    state: u16,
}

fn is_air_block(name: &str) -> bool {
    matches!(
        name,
        "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air"
    )
}

impl Spring {
    /// The `SpringFeature.place` checks before the world write: air above, a valid block below
    /// when `requires_block_below`, air (or a `features_cannot_replace` block) at the spring
    /// itself, and the rock/hole counts among four sides and below.
    fn fits(
        &self,
        above: &str,
        current: &str,
        below: &str,
        sides: [&str; 4],
        cannot_replace: &HashSet<String>,
    ) -> bool {
        if !is_air_block(above) {
            return false;
        }
        if self.requires_block_below && !self.valid_blocks.contains(below) {
            return false;
        }
        if !is_air_block(current) && !cannot_replace.contains(current) {
            return false;
        }
        let mut rocks = 0;
        let mut holes = 0;
        for name in [sides[0], sides[1], sides[2], sides[3], below] {
            if self.valid_blocks.contains(name) {
                rocks += 1;
            } else if is_air_block(name) {
                holes += 1;
            }
        }
        rocks == self.rock_count && holes == self.hole_count
    }
}

/// A `LakeFeature` (`minecraft:lake`) configuration.
struct Lake {
    fluid: u16,
    barrier: u16,
    can_place_feature: Predicate,
    can_replace_with_air_or_fluid: Predicate,
    can_replace_with_barrier: Predicate,
}

enum Kind {
    Ore(Ore),
    Disk(Disk),
    Geode(Box<Geode>),
    Spring(Spring),
    Lake(Box<Lake>),
    Iceberg(u16),
}

enum Rule {
    AnyOf(Vec<Rule>),
    AllOf(Vec<Rule>),
    Not(Box<Rule>),
    /// Whether each block state id is in the tag (one lookup per block instead of a name hash).
    Tag(Arc<Vec<bool>>),
    Height(i32, i32),
}

/// A `GeodeFeature` configuration.
struct Geode {
    filling: u16,
    inner: u16,
    alternate_inner: u16,
    middle: u16,
    outer: u16,
    inner_placements: Vec<u16>,
    invalid_blocks: Arc<Vec<bool>>,
    cannot_replace: Arc<Vec<bool>>,
    /// `filling`, `inner_layer`, `middle_layer`, `outer_layer`.
    layers: [f64; 4],
    crack_chance: f64,
    base_crack_size: f64,
    crack_point_offset: i32,
    use_alternate_layer0_chance: f64,
    use_potential_placements_chance: f64,
    placements_require_layer0_alternate: bool,
    outer_wall_distance: (i32, i32),
    distribution_points: (i32, i32),
    point_offset: (i32, i32),
    min_gen_offset: i32,
    max_gen_offset: i32,
    noise_multiplier: f64,
    invalid_blocks_threshold: i32,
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
    kind: Kind,
    /// The biomes with this feature; `None` when every biome of the dimension has it.
    biomes: Option<HashSet<String>>,
    /// Whether the feature writes only at its origin, so neighbouring chunks never need it.
    local_only: bool,
}

/// The features of one decoration step of the overworld, in vanilla order.
pub(super) struct Features {
    step: usize,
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

fn name_set(value: &Value) -> Option<HashSet<String>> {
    match value {
        Value::String(one) => Some(HashSet::from([one.clone()])),
        Value::Array(many) => many.iter().map(|v| v.as_str().map(str::to_owned)).collect(),
        _ => None,
    }
}

fn offset_of(value: &Value) -> [i32; 3] {
    let mut out = [0; 3];
    if let Some(list) = value["offset"].as_array() {
        for (slot, v) in out.iter_mut().zip(list) {
            *slot = v.as_i64().unwrap_or(0) as i32;
        }
    }
    out
}

fn predicate(value: &Value) -> Option<Predicate> {
    let list = |key: &str| -> Option<Vec<Predicate>> {
        value[key].as_array()?.iter().map(predicate).collect()
    };
    match value["type"].as_str()?.trim_start_matches("minecraft:") {
        "true" => Some(Predicate::True),
        "matching_blocks" => Some(Predicate::Blocks(
            name_set(&value["blocks"])?,
            offset_of(value),
        )),
        "matching_block_tag" => Some(Predicate::BlockTag(
            tag_bitmap(value["tag"].as_str()?)?,
            offset_of(value),
        )),
        "matching_fluids" => Some(Predicate::Fluids(
            name_set(&value["fluids"])?,
            offset_of(value),
        )),
        "solid" => Some(Predicate::Solid(offset_of(value))),
        "inside_world_bounds" => Some(Predicate::InsideWorldBounds(offset_of(value))),
        "not" => Some(Predicate::Not(Box::new(predicate(&value["predicate"])?))),
        "any_of" => Some(Predicate::AnyOf(list("predicates")?)),
        "all_of" => Some(Predicate::AllOf(list("predicates")?)),
        _ => None,
    }
}

fn state_provider(value: &Value) -> Option<StateProvider> {
    if value["type"].as_str().is_none() {
        return Some(StateProvider::Simple(
            super::structure_blocks::parse_state_json(value)?,
        ));
    }
    if value["type"].as_str()?.trim_start_matches("minecraft:") != "rule_based" {
        return None;
    }
    let rules = value["rules"]
        .as_array()?
        .iter()
        .map(|r| {
            Some((
                predicate(&r["if_true"])?,
                super::structure_blocks::parse_state_json(&r["then"])?,
            ))
        })
        .collect::<Option<Vec<_>>>()?;
    Some(StateProvider::Rules(
        rules,
        super::structure_blocks::parse_state_json(&value["fallback"])?,
    ))
}

fn disk(value: &Value) -> Option<Disk> {
    if value["type"].as_str()? != "minecraft:disk" {
        return None;
    }
    Some(Disk {
        radius: int_provider(&value["radius"])?,
        half_height: value["half_height"].as_i64()? as i32,
        target: predicate(&value["target"])?,
        provider: state_provider(&value["state_provider"])?,
    })
}

fn heightmap_kind(name: &str) -> Option<HeightmapKind> {
    match name {
        "OCEAN_FLOOR_WG" => Some(HeightmapKind::OceanFloorWg),
        "WORLD_SURFACE_WG" => Some(HeightmapKind::WorldSurfaceWg),
        _ => None,
    }
}

fn modifier(value: &Value) -> Option<Modifier> {
    match value["type"].as_str()?.trim_start_matches("minecraft:") {
        "count" => Some(Modifier::Count(int_provider(&value["count"])?)),
        "in_square" => Some(Modifier::InSquare),
        "biome" => Some(Modifier::Biome),
        "heightmap" => Some(Modifier::Heightmap(heightmap_kind(
            value["heightmap"].as_str()?,
        )?)),
        "offset" => Some(Modifier::Offset([
            value["x"].as_i64().unwrap_or(0) as i32,
            value["y"].as_i64().unwrap_or(0) as i32,
            value["z"].as_i64().unwrap_or(0) as i32,
        ])),
        "block_predicate_filter" => Some(Modifier::Filter(predicate(&value["predicate"])?)),
        "rarity_filter" => Some(Modifier::Rarity(value["chance"].as_i64()? as i32)),
        "environment_scan" => {
            let direction = match value["direction_of_search"].as_str()? {
                "up" => 1,
                "down" => -1,
                _ => return None,
            };
            let target = predicate(&value["target_condition"])?;
            let allowed = if value["allowed_search_condition"].is_null() {
                None
            } else {
                Some(predicate(&value["allowed_search_condition"])?)
            };
            let max_steps = value["max_steps"].as_i64()? as i32;
            Some(Modifier::EnvironmentScan {
                direction,
                target,
                allowed,
                max_steps,
            })
        }
        "surface_relative_threshold_filter" => Some(Modifier::SurfaceRelativeThreshold {
            heightmap: heightmap_kind(value["heightmap"].as_str()?)?,
            min_inclusive: value["min_inclusive"]
                .as_i64()
                .map_or(i32::MIN, |v| v as i32),
            max_inclusive: value["max_inclusive"]
                .as_i64()
                .map_or(i32::MAX, |v| v as i32),
        }),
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
                "very_biased_to_bottom" => Some(Modifier::HeightRange(Height::VeryBiasedToBottom(
                    min,
                    max,
                    h["inner"].as_i64().unwrap_or(1) as i32,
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
        "tag_match" => {
            let members = crate::game::block_tags::members(value["tag"].as_str()?)?;
            Some(Rule::Tag(Arc::new(
                (0..ferrite_data::blocks::STATE_COUNT)
                    .map(|id| {
                        ferrite_data::blocks::state(id as u16)
                            .is_some_and(|(name, _)| members.contains(name))
                    })
                    .collect(),
            )))
        }
        "height_match" => Some(Rule::Height(
            value["min_inclusive"].as_i64()? as i32,
            value["max_inclusive"].as_i64()? as i32,
        )),
        _ => None,
    }
}

fn tag_bitmap(tag: &str) -> Option<Arc<Vec<bool>>> {
    let members = crate::game::block_tags::members(tag)?;
    Some(Arc::new(
        (0..ferrite_data::blocks::STATE_COUNT)
            .map(|id| {
                ferrite_data::blocks::state(id as u16)
                    .is_some_and(|(name, _)| members.contains(name))
            })
            .collect(),
    ))
}

fn range_of(value: &Value, default: (i32, i32)) -> (i32, i32) {
    if value.is_null() {
        return default;
    }
    match int_provider(value) {
        Some(IntProvider::Constant(n)) => (n, n),
        Some(IntProvider::Uniform(lo, hi)) => (lo, hi),
        None => default,
    }
}

/// A geode block provider: `{"id": "minecraft:air"}`, a plain state, or a state name.
fn geode_state(value: &Value) -> Option<u16> {
    if let Some(text) = value.as_str() {
        return crate::game::structure_template::parse_state(text);
    }
    if let Some(id) = value["id"].as_str() {
        return crate::game::structure_template::parse_state(id);
    }
    super::structure_blocks::parse_state_json(value)
}

fn geode(value: &Value) -> Option<Geode> {
    if value["type"].as_str()? != "minecraft:geode" {
        return None;
    }
    let blocks = &value["blocks"];
    let layers = &value["layers"];
    let crack = &value["crack"];
    let number = |v: &Value, default: f64| v.as_f64().unwrap_or(default);
    Some(Geode {
        filling: geode_state(&blocks["filling_provider"])?,
        inner: geode_state(&blocks["inner_layer_provider"])?,
        alternate_inner: geode_state(&blocks["alternate_inner_layer_provider"])?,
        middle: geode_state(&blocks["middle_layer_provider"])?,
        outer: geode_state(&blocks["outer_layer_provider"])?,
        inner_placements: blocks["inner_placements"]
            .as_array()?
            .iter()
            .map(geode_state)
            .collect::<Option<Vec<_>>>()?,
        invalid_blocks: tag_bitmap(blocks["invalid_blocks"].as_str()?)?,
        cannot_replace: tag_bitmap(blocks["cannot_replace"].as_str()?)?,
        layers: [
            number(&layers["filling"], 1.7),
            number(&layers["inner_layer"], 2.2),
            number(&layers["middle_layer"], 3.2),
            number(&layers["outer_layer"], 4.2),
        ],
        crack_chance: number(&crack["generate_crack_chance"], 1.0),
        base_crack_size: number(&crack["base_crack_size"], 2.0),
        crack_point_offset: crack["crack_point_offset"].as_i64().unwrap_or(2) as i32,
        use_alternate_layer0_chance: number(&value["use_alternate_layer0_chance"], 0.0),
        use_potential_placements_chance: number(&value["use_potential_placements_chance"], 0.35),
        placements_require_layer0_alternate: value["placements_require_layer0_alternate"]
            .as_bool()
            .unwrap_or(true),
        outer_wall_distance: range_of(&value["outer_wall_distance"], (4, 5)),
        distribution_points: range_of(&value["distribution_points"], (3, 4)),
        point_offset: range_of(&value["point_offset"], (1, 2)),
        min_gen_offset: value["min_gen_offset"].as_i64().unwrap_or(-16) as i32,
        max_gen_offset: value["max_gen_offset"].as_i64().unwrap_or(16) as i32,
        noise_multiplier: number(&value["noise_multiplier"], 0.05),
        invalid_blocks_threshold: value["invalid_blocks_threshold"].as_i64()? as i32,
    })
}

/// The block state of a spring: `spring_water` and `spring_lava` name `falling`, a fluid
/// property that is not part of the block state, so unknown properties fall back to the block's
/// default state (a source block for water and lava).
fn spring_state(value: &Value) -> Option<u16> {
    if let Some(state) = super::structure_blocks::parse_state_json(value) {
        return Some(state);
    }
    let name = value["Name"]
        .as_str()
        .or_else(|| value["name"].as_str())
        .or_else(|| value["id"].as_str())?;
    ferrite_data::blocks::state_id(name, &[])
}

fn simple_state_provider(value: &Value) -> Option<u16> {
    if value["type"]
        .as_str()
        .is_some_and(|t| t.trim_start_matches("minecraft:") == "simple_state_provider")
    {
        return super::structure_blocks::parse_state_json(&value["state"]);
    }
    super::structure_blocks::parse_state_json(value)
}

fn iceberg(value: &Value) -> Option<u16> {
    if value["type"].as_str()? != "minecraft:iceberg" {
        return None;
    }
    super::structure_blocks::parse_state_json(&value["state"])
}

fn lake(value: &Value) -> Option<Lake> {
    if value["type"].as_str()? != "minecraft:lake" {
        return None;
    }
    Some(Lake {
        fluid: simple_state_provider(&value["fluid"])?,
        barrier: simple_state_provider(&value["barrier"])?,
        can_place_feature: predicate(&value["can_place_feature"])?,
        can_replace_with_air_or_fluid: predicate(&value["can_replace_with_air_or_fluid"])?,
        can_replace_with_barrier: predicate(&value["can_replace_with_barrier"])?,
    })
}

fn spring(value: &Value) -> Option<Spring> {
    if value["type"].as_str()? != "minecraft:spring_feature" {
        return None;
    }
    Some(Spring {
        rock_count: value["rock_count"].as_i64().unwrap_or(4) as i32,
        hole_count: value["hole_count"].as_i64().unwrap_or(1) as i32,
        requires_block_below: value["requires_block_below"].as_bool().unwrap_or(true),
        valid_blocks: name_set(&value["valid_blocks"])?,
        state: spring_state(&value["state"])?,
    })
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

    pub(super) fn next_bool(&mut self) -> bool {
        self.next(1) != 0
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

/// A state with one property changed, when the block has it.
fn set_property(state: u16, key: &str, value: &str) -> u16 {
    let Some((name, props)) = ferrite_data::blocks::state(state) else {
        return state;
    };
    if !props.iter().any(|(k, _)| *k == key) {
        return state;
    }
    let refs: Vec<(&str, &str)> = props
        .iter()
        .map(|(k, v)| if *k == key { (*k, value) } else { (*k, *v) })
        .collect();
    ferrite_data::blocks::state_id(name, &refs).unwrap_or(state)
}

/// `FluidState.isSource` of a block state: a still water block or a waterlogged block.
fn is_water_source(state: u16) -> bool {
    let Some((name, props)) = ferrite_data::blocks::state(state) else {
        return false;
    };
    (name == "minecraft:water" && props.iter().any(|(k, v)| *k == "level" && *v == "0"))
        || props
            .iter()
            .any(|(k, v)| *k == "waterlogged" && *v == "true")
}

/// `Blocks.WATER` with a full fluid (`BuddingAmethystBlock.canClusterGrowAtState`).
fn is_full_water(state: u16) -> bool {
    ferrite_data::blocks::state(state).is_some_and(|(name, props)| {
        name == "minecraft:water" && props.iter().any(|(k, v)| *k == "level" && *v == "0")
    })
}

fn between(random: &mut WorldgenRandom, min: i32, max: i32) -> i32 {
    random.next_i32_bound(max - min + 1) + min
}

/// `HeightProvider.sample` for the providers the decoration steps use.
fn sample_height(height: &Height, random: &mut WorldgenRandom, min_y: i32, depth: i32) -> i32 {
    let (lo, hi) = match height {
        Height::Uniform(lo, hi)
        | Height::Trapezoid(lo, hi, _)
        | Height::VeryBiasedToBottom(lo, hi, _) => (lo, hi),
    };
    let (min, max) = (lo.resolve(min_y, depth), hi.resolve(min_y, depth));
    if min > max {
        return min;
    }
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
        // `VeryBiasedToBottomHeight.sample`: a uniform upper bound, then two more draws that
        // keep lowering it, all inclusive.
        Height::VeryBiasedToBottom(_, _, inner) => {
            let inner = (*inner).max(1);
            if max - min - inner < 0 {
                min
            } else {
                let upper = between(random, min + inner, max);
                let middle = between(random, min, upper - 1);
                between(random, min, middle - 1 + inner)
            }
        }
    }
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

impl Features {
    /// Loads `step` from `data_root` (`vanilla/<version>/generated/data/minecraft`) with the
    /// overworld biome order of the multi-noise `report`.
    pub(super) fn load(data_root: &Path, report: &Path, step: usize) -> Option<Self> {
        let parameters = read_json(report)?;
        let mut biomes: Vec<String> = Vec::new();
        for item in parameters["biomes"].as_array()? {
            let name = item["biome"].as_str()?.to_owned();
            if !biomes.contains(&name) {
                biomes.push(name);
            }
        }
        let (order, membership) = sorted_step(data_root, &biomes, step)?;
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
            let Some(kind) = configured.as_ref().and_then(|c| {
                ore(c)
                    .map(Kind::Ore)
                    .or_else(|| disk(c).map(Kind::Disk))
                    .or_else(|| geode(c).map(|g| Kind::Geode(Box::new(g))))
                    .or_else(|| spring(c).map(Kind::Spring))
                    .or_else(|| lake(c).map(|l| Kind::Lake(Box::new(l))))
                    .or_else(|| iceberg(c).map(Kind::Iceberg))
            }) else {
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
            let local_only = matches!(kind, Kind::Spring(_));
            entries.push(Entry {
                index,
                modifiers,
                kind,
                biomes: have,
                local_only,
            });
        }
        (!entries.is_empty()).then_some(Self { step, entries })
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
                    if entry.local_only && (ox, oz) != chunk {
                        continue;
                    }
                    let mut random =
                        decoration_random(seed, ox, oz, entry.index as i64, self.step as i64);
                    let mut world = World {
                        seed,
                        chunk,
                        origin: (ox, oz),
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
    /// The geode noise (`NormalNoise.createParity(-4, 1.0)` on `LegacyRandomSource(seed)`).
    geode_noise: Option<Arc<ferrite_worldgen::noise::NormalNoise>>,
}

struct World<'a> {
    seed: u64,
    chunk: (i32, i32),
    /// The chunk the running feature started in.
    origin: (i32, i32),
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
            match &entry.kind {
                Kind::Ore(ore) => self.place_ore(ore, random, pos),
                Kind::Disk(disk) => self.place_disk(disk, random, pos),
                Kind::Geode(geode) => self.place_geode(geode, random, pos),
                Kind::Spring(spring) => self.place_spring(spring, pos),
                Kind::Lake(lake) => self.place_lake(lake, random, pos),
                Kind::Iceberg(state) => self.place_iceberg(*state, random, pos),
            }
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
                let y = sample_height(height, random, self.min_y, self.depth);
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
            Modifier::Heightmap(kind) => {
                let height = self.heightmap_at(*kind, pos[0], pos[2]);
                if height > self.min_y {
                    self.run(entry, random, at + 1, [pos[0], height, pos[2]]);
                }
            }
            Modifier::Offset(by) => {
                let moved = [pos[0] + by[0], pos[1] + by[1], pos[2] + by[2]];
                self.run(entry, random, at + 1, moved);
            }
            Modifier::Filter(filter) => {
                if self.test(filter, pos) {
                    self.run(entry, random, at + 1, pos);
                }
            }
            Modifier::Rarity(chance) => {
                if random.next_f32() < 1.0 / *chance as f32 {
                    self.run(entry, random, at + 1, pos);
                }
            }
            Modifier::EnvironmentScan {
                direction,
                target,
                allowed,
                max_steps,
            } => {
                let mut cursor = pos;
                if let Some(allow) = allowed
                    && !self.test(allow, cursor)
                {
                    return;
                }
                let max_y = self.min_y + self.depth;
                for _ in 0..*max_steps {
                    if self.test(target, cursor) {
                        self.run(entry, random, at + 1, cursor);
                        return;
                    }
                    cursor[1] += *direction;
                    if cursor[1] < self.min_y || cursor[1] >= max_y {
                        return;
                    }
                    if let Some(allow) = allowed
                        && !self.test(allow, cursor)
                    {
                        break;
                    }
                }
                if self.test(target, cursor) {
                    self.run(entry, random, at + 1, cursor);
                }
            }
            Modifier::SurfaceRelativeThreshold {
                heightmap,
                min_inclusive,
                max_inclusive,
            } => {
                let h = i64::from(self.heightmap_at(*heightmap, pos[0], pos[2]));
                let y = i64::from(pos[1]);
                if h + i64::from(*min_inclusive) <= y && y <= h + i64::from(*max_inclusive) {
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
            Rule::Tag(set) => set.get(usize::from(state)).copied().unwrap_or(false),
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

    fn name_at(&self, x: i32, y: i32, z: i32) -> Option<&'static str> {
        self.block_at(x, y, z)
            .and_then(ferrite_data::blocks::state)
            .map(|(name, _)| name)
    }

    fn is_air(&self, x: i32, y: i32, z: i32) -> bool {
        self.name_at(x, y, z).is_some_and(is_air_block)
    }

    /// The block ids of `FEATURES_CANNOT_REPLACE`, read once.
    fn cannot_replace() -> &'static HashSet<String> {
        static SET: std::sync::OnceLock<HashSet<String>> = std::sync::OnceLock::new();
        SET.get_or_init(|| {
            crate::game::block_tags::members("minecraft:features_cannot_replace")
                .map(|set| (*set).clone())
                .unwrap_or_default()
        })
    }

    /// `SpringFeature.place`.
    fn place_spring(&mut self, spring: &Spring, pos: [i32; 3]) {
        let [x, y, z] = pos;
        let (Some(above), Some(current), Some(below)) = (
            self.name_at(x, y + 1, z),
            self.name_at(x, y, z),
            self.name_at(x, y - 1, z),
        ) else {
            return;
        };
        let (Some(west), Some(east), Some(north), Some(south)) = (
            self.name_at(x - 1, y, z),
            self.name_at(x + 1, y, z),
            self.name_at(x, y, z - 1),
            self.name_at(x, y, z + 1),
        ) else {
            return;
        };
        if spring.fits(
            above,
            current,
            below,
            [west, east, north, south],
            Self::cannot_replace(),
        ) && let Some(at) = self.index(x, y, z)
        {
            self.blocks[at] = spring.state;
        }
    }

    fn heightmap_at(&self, kind: HeightmapKind, x: i32, z: i32) -> i32 {
        match kind {
            HeightmapKind::OceanFloorWg => {
                let (lx, lz) = (x - self.chunk.0 * 16, z - self.chunk.1 * 16);
                if (0..16).contains(&lx) && (0..16).contains(&lz) {
                    static BLOCKING: std::sync::OnceLock<Vec<bool>> = std::sync::OnceLock::new();
                    let blocking = BLOCKING.get_or_init(|| {
                        let members = crate::game::block_tags::members(
                            "minecraft:blocks_motion_in_heightmap",
                        );
                        (0..ferrite_data::blocks::STATE_COUNT)
                            .map(|id| {
                                members.as_ref().is_some_and(|set| {
                                    ferrite_data::blocks::state(id as u16)
                                        .is_some_and(|(n, _)| set.contains(n))
                                })
                            })
                            .collect()
                    });
                    let layers = self.blocks.len() / 256;
                    let col = lz as usize * 16 + lx as usize;
                    for y in (0..layers).rev() {
                        if blocking
                            .get(usize::from(self.blocks[y * 256 + col]))
                            .copied()
                            .unwrap_or(false)
                        {
                            return self.min_y + y as i32 + 1;
                        }
                    }
                    self.min_y
                } else {
                    self.host.ocean_floor(self.origin, x, z)
                }
            }
            HeightmapKind::WorldSurfaceWg => {
                let top = self.min_y + self.depth - 1;
                for y in (self.min_y..=top).rev() {
                    if self
                        .block_at(x, y, z)
                        .is_some_and(|s| !ferrite_data::block_props::get(s).is_air)
                    {
                        return y + 1;
                    }
                }
                self.min_y
            }
        }
    }

    fn test(&self, predicate: &Predicate, pos: [i32; 3]) -> bool {
        let name_at = |by: &[i32; 3]| {
            self.block_at(pos[0] + by[0], pos[1] + by[1], pos[2] + by[2])
                .and_then(ferrite_data::blocks::state)
                .map(|(name, _)| name)
        };
        match predicate {
            Predicate::True => true,
            Predicate::Blocks(set, by) => name_at(by).is_some_and(|n| set.contains(n)),
            Predicate::BlockTag(set, by) => self
                .block_at(pos[0] + by[0], pos[1] + by[1], pos[2] + by[2])
                .is_some_and(|s| set.get(usize::from(s)).copied().unwrap_or(false)),
            Predicate::Fluids(set, by) => name_at(by).is_some_and(|n| set.contains(n)),
            Predicate::Solid(by) => name_at(by).is_some_and(|n| {
                !matches!(
                    n,
                    "minecraft:air"
                        | "minecraft:cave_air"
                        | "minecraft:void_air"
                        | "minecraft:water"
                        | "minecraft:lava"
                )
            }),
            Predicate::InsideWorldBounds(by) => {
                let y = pos[1] + by[1];
                y >= self.min_y && y < self.min_y + self.depth
            }
            Predicate::Not(inner) => !self.test(inner, pos),
            Predicate::AnyOf(list) => list.iter().any(|p| self.test(p, pos)),
            Predicate::AllOf(list) => list.iter().all(|p| self.test(p, pos)),
        }
    }

    /// `DiskFeature.place`.
    fn place_disk(&mut self, disk: &Disk, random: &mut WorldgenRandom, origin: [i32; 3]) {
        let top = origin[1] + disk.half_height;
        let bottom = origin[1] - disk.half_height - 1;
        let r = match disk.radius {
            IntProvider::Constant(n) => n,
            IntProvider::Uniform(lo, hi) => between(random, lo, hi),
        };
        for z in origin[2] - r..=origin[2] + r {
            for x in origin[0] - r..=origin[0] + r {
                let (xd, zd) = (x - origin[0], z - origin[2]);
                if xd * xd + zd * zd > r * r {
                    continue;
                }
                for y in (bottom + 1..=top).rev() {
                    let pos = [x, y, z];
                    if !self.test(&disk.target, pos) {
                        continue;
                    }
                    let state = match &disk.provider {
                        StateProvider::Simple(state) => *state,
                        StateProvider::Rules(rules, fallback) => rules
                            .iter()
                            .find(|(p, _)| self.test(p, pos))
                            .map_or(*fallback, |(_, state)| *state),
                    };
                    if let Some(at) = self.index(x, y, z) {
                        self.blocks[at] = state;
                    }
                }
            }
        }
    }

    /// `GeodeFeature.place`. Only the blocks of this chunk are written; the other chunks that the
    /// geode reaches replay it themselves.
    fn place_geode(&mut self, g: &Geode, random: &mut WorldgenRandom, origin: [i32; 3]) {
        use ferrite_worldgen::random::LegacyRandom;
        let points_count = between(random, g.distribution_points.0, g.distribution_points.1);
        let seed = self.seed;
        let noise = Arc::clone(self.scratch.geode_noise.get_or_insert_with(|| {
            Arc::new(ferrite_worldgen::noise::NormalNoise::new(
                &mut LegacyRandom::new(seed),
                -4,
                &[1.0],
            ))
        }));
        let crack_adjustment = f64::from(points_count) / f64::from(g.outer_wall_distance.1);
        let inner_air = 1.0 / g.layers[0].sqrt();
        let innermost = 1.0 / (g.layers[1] + crack_adjustment).sqrt();
        let inner_crust = 1.0 / (g.layers[2] + crack_adjustment).sqrt();
        let outer_crust = 1.0 / (g.layers[3] + crack_adjustment).sqrt();
        let crack_size = 1.0
            / (g.base_crack_size
                + random.next_f64() / 2.0
                + if points_count > 3 {
                    crack_adjustment
                } else {
                    0.0
                })
            .sqrt();
        let generate_crack = f64::from(random.next_f32()) < g.crack_chance;
        let mut invalid = 0;
        let mut points: Vec<([i32; 3], i32)> = Vec::new();
        for _ in 0..points_count {
            let x = between(random, g.outer_wall_distance.0, g.outer_wall_distance.1);
            let y = between(random, g.outer_wall_distance.0, g.outer_wall_distance.1);
            let z = between(random, g.outer_wall_distance.0, g.outer_wall_distance.1);
            let pos = [origin[0] + x, origin[1] + y, origin[2] + z];
            let state = self.block_at(pos[0], pos[1], pos[2]);
            let bad = state.is_some_and(|s| {
                ferrite_data::block_props::get(s).is_air
                    || g.invalid_blocks
                        .get(usize::from(s))
                        .copied()
                        .unwrap_or(false)
            });
            if bad {
                invalid += 1;
                if invalid > g.invalid_blocks_threshold {
                    return;
                }
            }
            let offset = between(random, g.point_offset.0, g.point_offset.1);
            points.push((pos, offset));
        }
        let mut crack_points: Vec<[i32; 3]> = Vec::new();
        if generate_crack {
            let k = random.next_i32_bound(4);
            let c = points_count * 2 + 1;
            let (dx, dz) = match k {
                0 => (c, 0),
                1 => (0, c),
                2 => (c, c),
                _ => (0, 0),
            };
            for dy in [7, 5, 1] {
                crack_points.push([origin[0] + dx, origin[1] + dy, origin[2] + dz]);
            }
        }
        let dist_sq = |a: [i32; 3], b: [i32; 3]| {
            let (dx, dy, dz) = (a[0] - b[0], a[1] - b[1], a[2] - b[2]);
            f64::from(dx) * f64::from(dx)
                + f64::from(dy) * f64::from(dy)
                + f64::from(dz) * f64::from(dz)
        };
        let mut potential: Vec<[i32; 3]> = Vec::new();
        let (lo, hi) = (g.min_gen_offset, g.max_gen_offset);
        for z in origin[2] + lo..=origin[2] + hi {
            for y in origin[1] + lo..=origin[1] + hi {
                for x in origin[0] + lo..=origin[0] + hi {
                    let pos = [x, y, z];
                    let offset =
                        f64::from(noise.get_value(f64::from(x), f64::from(y), f64::from(z)) as f32)
                            * g.noise_multiplier;
                    let mut shell = 0.0;
                    for (point, extra) in &points {
                        shell += 1.0 / (dist_sq(pos, *point) + f64::from(*extra)).sqrt() + offset;
                    }
                    if shell < outer_crust {
                        continue;
                    }
                    if shell >= inner_air {
                        self.geode_set(g, pos, g.filling);
                        continue;
                    }
                    let mut crack_sum = 0.0;
                    for point in &crack_points {
                        crack_sum += 1.0
                            / (dist_sq(pos, *point) + f64::from(g.crack_point_offset)).sqrt()
                            + offset;
                    }
                    if generate_crack && crack_sum >= crack_size {
                        self.geode_set(g, pos, self.air_state());
                        continue;
                    }
                    if shell >= innermost {
                        let alternate =
                            f64::from(random.next_f32()) < g.use_alternate_layer0_chance;
                        self.geode_set(
                            g,
                            pos,
                            if alternate {
                                g.alternate_inner
                            } else {
                                g.inner
                            },
                        );
                        if g.placements_require_layer0_alternate && !alternate
                            || f64::from(random.next_f32()) >= g.use_potential_placements_chance
                        {
                            continue;
                        }
                        potential.push(pos);
                        continue;
                    }
                    if shell >= inner_crust {
                        self.geode_set(g, pos, g.middle);
                        continue;
                    }
                    self.geode_set(g, pos, g.outer);
                }
            }
        }
        const DIRECTIONS: [(&str, [i32; 3]); 6] = [
            ("down", [0, -1, 0]),
            ("up", [0, 1, 0]),
            ("north", [0, 0, -1]),
            ("south", [0, 0, 1]),
            ("west", [-1, 0, 0]),
            ("east", [1, 0, 0]),
        ];
        for crystal in potential {
            let mut state =
                g.inner_placements[random.next_i32_bound(g.inner_placements.len() as i32) as usize];
            for (name, step) in DIRECTIONS {
                state = set_property(state, "facing", name);
                let at = [
                    crystal[0] + step[0],
                    crystal[1] + step[1],
                    crystal[2] + step[2],
                ];
                let Some(there) = self.block_at(at[0], at[1], at[2]) else {
                    continue;
                };
                state = set_property(
                    state,
                    "waterlogged",
                    if is_water_source(there) {
                        "true"
                    } else {
                        "false"
                    },
                );
                let free = ferrite_data::block_props::get(there).is_air || is_full_water(there);
                if free {
                    self.geode_set(g, at, state);
                    break;
                }
            }
        }
    }

    fn air_state(&self) -> u16 {
        ferrite_data::blocks::default_state("minecraft:air").unwrap_or(0)
    }

    fn cave_air_state(&self) -> u16 {
        ferrite_data::blocks::default_state("minecraft:cave_air")
            .unwrap_or_else(|| self.air_state())
    }

    /// `IcebergFeature.place`: builds the above-water dome, smooths overhangs/thin edges, builds
    /// the steeper underwater keel, and optionally carves an elliptical cutout. Uses a local
    /// overlay so `smooth` and `carve` observe blocks written across chunk boundaries.
    fn place_iceberg(&mut self, main_block: u16, random: &mut WorldgenRandom, origin: [i32; 3]) {
        const SEA_LEVEL: i32 = 63;
        let pos = [origin[0], SEA_LEVEL, origin[2]];
        let snow_on_top = random.next_f64() > 0.7;
        let angle = random.next_f64() * 2.0 * std::f64::consts::PI;
        let ellipse_a = 11 - random.next_i32_bound(5);
        let ellipse_c = 3 + random.next_i32_bound(3);
        let is_ellipse = random.next_f64() > 0.7;
        let mut height = if is_ellipse {
            random.next_i32_bound(6) + 6
        } else {
            random.next_i32_bound(15) + 3
        };
        if !is_ellipse && random.next_f64() > 0.9 {
            height += random.next_i32_bound(19) + 7;
        }
        let underwater_depth = (height + random.next_i32_bound(11)).min(18);
        let radius_top = (height + random.next_i32_bound(7) - random.next_i32_bound(5)).min(11);
        let max_r = if is_ellipse { ellipse_a } else { 11 };

        let mut overlay: HashMap<[i32; 3], u16> = HashMap::new();
        let states = IcebergStates::load(main_block);

        for dx in -max_r..max_r {
            for dz in -max_r..max_r {
                for dy in 0..height {
                    let r = if is_ellipse {
                        iceberg_radius_ellipse(dy, height, radius_top)
                    } else {
                        iceberg_radius_round(random, dy, height, radius_top)
                    };
                    if is_ellipse || dx < r {
                        self.iceberg_gen_block(
                            &mut overlay,
                            &states,
                            random,
                            pos,
                            height,
                            [dx, dy, dz],
                            r,
                            max_r,
                            is_ellipse,
                            ellipse_c,
                            angle,
                            snow_on_top,
                        );
                    }
                }
            }
        }

        self.iceberg_smooth(
            &mut overlay,
            &states,
            pos,
            radius_top,
            height,
            is_ellipse,
            ellipse_a,
        );

        for dx in -max_r..max_r {
            for dz in -max_r..max_r {
                let mut dy = -1;
                while dy > -underwater_depth {
                    let eff_max_r = if is_ellipse {
                        ((max_r as f32)
                            * (1.0
                                - (f64::from(dy).powi(2) as f32) / (underwater_depth as f32 * 8.0)))
                            .ceil() as i32
                    } else {
                        max_r
                    };
                    let r = iceberg_radius_steep(random, -dy, underwater_depth, radius_top);
                    if dx < r {
                        self.iceberg_gen_block(
                            &mut overlay,
                            &states,
                            random,
                            pos,
                            underwater_depth,
                            [dx, dy, dz],
                            r,
                            eff_max_r,
                            is_ellipse,
                            ellipse_c,
                            angle,
                            snow_on_top,
                        );
                    }
                    dy -= 1;
                }
            }
        }

        let do_cutout = if is_ellipse {
            random.next_f64() > 0.1
        } else {
            random.next_f64() > 0.7
        };
        if do_cutout {
            self.iceberg_cutout(
                &mut overlay,
                &states,
                random,
                radius_top,
                height,
                pos,
                is_ellipse,
                ellipse_a,
                angle,
                ellipse_c,
            );
        }
    }

    fn iceberg_get(&self, overlay: &HashMap<[i32; 3], u16>, p: [i32; 3]) -> Option<u16> {
        overlay
            .get(&p)
            .copied()
            .or_else(|| self.block_at(p[0], p[1], p[2]))
    }

    fn iceberg_set(&mut self, overlay: &mut HashMap<[i32; 3], u16>, p: [i32; 3], state: u16) {
        overlay.insert(p, state);
        if let Some(at) = self.index(p[0], p[1], p[2]) {
            self.blocks[at] = state;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn iceberg_gen_block(
        &mut self,
        overlay: &mut HashMap<[i32; 3], u16>,
        states: &IcebergStates,
        random: &mut WorldgenRandom,
        pos: [i32; 3],
        height: i32,
        d: [i32; 3],
        radius: i32,
        max_r: i32,
        is_ellipse: bool,
        ellipse_c: i32,
        angle: f64,
        snow_on_top: bool,
    ) {
        let dist = if is_ellipse {
            iceberg_signed_dist_ellipse(
                d[0],
                d[2],
                [0, 0, 0],
                max_r,
                iceberg_ellipse_c(d[1], height, ellipse_c),
                angle,
            )
        } else {
            iceberg_signed_dist_circle(d[0], d[2], [0, 0, 0], radius, random)
        };
        if dist < 0.0 {
            let p = [pos[0] + d[0], pos[1] + d[1], pos[2] + d[2]];
            let threshold = if is_ellipse {
                -0.5
            } else {
                f64::from(-6 - random.next_i32_bound(3))
            };
            if dist > threshold && random.next_f64() > 0.9 {
                return;
            }
            self.iceberg_set_block(
                overlay,
                states,
                p,
                random,
                height - d[1],
                height,
                is_ellipse,
                snow_on_top,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn iceberg_set_block(
        &mut self,
        overlay: &mut HashMap<[i32; 3], u16>,
        states: &IcebergStates,
        p: [i32; 3],
        random: &mut WorldgenRandom,
        height_remaining: i32,
        height: i32,
        is_ellipse: bool,
        snow_on_top: bool,
    ) {
        let Some(existing) = self.iceberg_get(overlay, p) else {
            return;
        };
        let is_air = ferrite_data::block_props::get(existing).is_air;
        let is_water = existing == states.water
            || ferrite_data::blocks::state(existing).is_some_and(|(n, _)| n == "minecraft:water");
        if is_air || existing == states.snow_block || existing == states.ice || is_water {
            let allow_snow = !is_ellipse || random.next_f64() > 0.05;
            let div = if is_ellipse { 3 } else { 2 };
            if snow_on_top
                && !is_water
                && f64::from(height_remaining)
                    <= f64::from(random.next_i32_bound((height / div).max(1)))
                        + f64::from(height) * 0.6
                && allow_snow
            {
                self.iceberg_set(overlay, p, states.snow_block);
            } else {
                self.iceberg_set(overlay, p, states.main_block);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn iceberg_smooth(
        &mut self,
        overlay: &mut HashMap<[i32; 3], u16>,
        states: &IcebergStates,
        pos: [i32; 3],
        radius_top: i32,
        height: i32,
        is_ellipse: bool,
        ellipse_a: i32,
    ) {
        let r = if is_ellipse {
            ellipse_a
        } else {
            radius_top / 2
        };
        for dx in -r..=r {
            for dz in -r..=r {
                for dy in 0..=height {
                    let p = [pos[0] + dx, pos[1] + dy, pos[2] + dz];
                    let Some(state) = self.iceberg_get(overlay, p) else {
                        continue;
                    };
                    if states.is_iceberg(state) || states.is_snow_layer(state) {
                        let below_air = self
                            .iceberg_get(overlay, [p[0], p[1] - 1, p[2]])
                            .is_some_and(|s| ferrite_data::block_props::get(s).is_air);
                        if below_air {
                            self.iceberg_set(overlay, p, states.air);
                            self.iceberg_set(overlay, [p[0], p[1] + 1, p[2]], states.air);
                        } else if states.is_iceberg(state) {
                            let non_iceberg = [
                                [p[0] - 1, p[1], p[2]],
                                [p[0] + 1, p[1], p[2]],
                                [p[0], p[1], p[2] - 1],
                                [p[0], p[1], p[2] + 1],
                            ]
                            .into_iter()
                            .filter(|&n| {
                                self.iceberg_get(overlay, n)
                                    .is_none_or(|s| !states.is_iceberg(s))
                            })
                            .count();
                            if non_iceberg >= 3 {
                                self.iceberg_set(overlay, p, states.air);
                            }
                        }
                    }
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn iceberg_cutout(
        &mut self,
        overlay: &mut HashMap<[i32; 3], u16>,
        states: &IcebergStates,
        random: &mut WorldgenRandom,
        radius_top: i32,
        height: i32,
        pos: [i32; 3],
        is_ellipse: bool,
        ellipse_a: i32,
        angle: f64,
        ellipse_c: i32,
    ) {
        let sx = if random.next_bool() { -1 } else { 1 };
        let sz = if random.next_bool() { -1 } else { 1 };
        let mut ox = random.next_i32_bound((radius_top / 2 - 2).max(1));
        if random.next_bool() {
            ox = radius_top / 2 + 1
                - random.next_i32_bound((radius_top - radius_top / 2 - 1).max(1));
        }
        let mut oz = random.next_i32_bound((radius_top / 2 - 2).max(1));
        if random.next_bool() {
            oz = radius_top / 2 + 1
                - random.next_i32_bound((radius_top - radius_top / 2 - 1).max(1));
        }
        if is_ellipse {
            ox = random.next_i32_bound((ellipse_a - 5).max(1));
            oz = ox;
        }
        let center = [sx * ox, 0, sz * oz];
        let cut_angle = if is_ellipse {
            angle + std::f64::consts::FRAC_PI_2
        } else {
            random.next_f64() * 2.0 * std::f64::consts::PI
        };
        for dy in 0..(height - 3) {
            let r = iceberg_radius_round(random, dy, height, radius_top);
            self.iceberg_carve(
                overlay, states, r, dy, pos, false, cut_angle, center, ellipse_a, ellipse_c,
            );
        }
        let mut dy = -1;
        while dy > -height + random.next_i32_bound(5) {
            let r = iceberg_radius_steep(random, -dy, height, radius_top);
            self.iceberg_carve(
                overlay, states, r, dy, pos, true, cut_angle, center, ellipse_a, ellipse_c,
            );
            dy -= 1;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn iceberg_carve(
        &mut self,
        overlay: &mut HashMap<[i32; 3], u16>,
        states: &IcebergStates,
        radius: i32,
        dy: i32,
        pos: [i32; 3],
        underwater: bool,
        angle: f64,
        center: [i32; 3],
        ellipse_a: i32,
        ellipse_c: i32,
    ) {
        let a = radius + 1 + ellipse_a / 3;
        let c = (radius - 3).min(3) + ellipse_c / 2 - 1;
        for dx in -a..a {
            for dz in -a..a {
                if iceberg_signed_dist_ellipse(dx, dz, center, a, c, angle) < 0.0 {
                    let p = [pos[0] + dx, pos[1] + dy, pos[2] + dz];
                    let Some(state) = self.iceberg_get(overlay, p) else {
                        continue;
                    };
                    if states.is_iceberg(state) || state == states.snow_block {
                        if underwater {
                            self.iceberg_set(overlay, p, states.water);
                        } else {
                            self.iceberg_set(overlay, p, states.air);
                            let above = [p[0], p[1] + 1, p[2]];
                            if self
                                .iceberg_get(overlay, above)
                                .is_some_and(|s| states.is_snow_layer(s))
                            {
                                self.iceberg_set(overlay, above, states.air);
                            }
                        }
                    }
                }
            }
        }
    }

    /// `LakeFeature.place`: union of 4..=7 random ellipsoids in a 16x8x16 box, boundary check
    /// against liquids above and non-solid/non-fluid below, carving to `cave_air` / `fluid`, and
    /// lining the shell with `barrier`.
    fn place_lake(&mut self, lake: &Lake, random: &mut WorldgenRandom, pos: [i32; 3]) {
        if pos[1] <= self.min_y + 4 {
            return;
        }
        let origin = [pos[0] - 8, pos[1] - 4, pos[2] - 8];
        let mut grid = [false; 2048];
        let blobs = random.next_i32_bound(4) + 4;
        for _ in 0..blobs {
            let xr = random.next_f64() * 6.0 + 3.0;
            let yr = random.next_f64() * 4.0 + 2.0;
            let zr = random.next_f64() * 6.0 + 3.0;
            let xp = random.next_f64() * (16.0 - xr - 2.0) + 1.0 + xr / 2.0;
            let yp = random.next_f64() * (8.0 - yr - 4.0) + 2.0 + yr / 2.0;
            let zp = random.next_f64() * (16.0 - zr - 2.0) + 1.0 + zr / 2.0;
            for x in 1..15usize {
                for z in 1..15usize {
                    for y in 1..7usize {
                        let xd = (x as f64 - xp) / (xr / 2.0);
                        let yd = (y as f64 - yp) / (yr / 2.0);
                        let zd = (z as f64 - zp) / (zr / 2.0);
                        if xd * xd + yd * yd + zd * zd < 1.0 {
                            grid[(x * 16 + z) * 8 + y] = true;
                        }
                    }
                }
            }
        }
        let is_border = |grid: &[bool; 2048], x: usize, z: usize, y: usize| {
            !grid[(x * 16 + z) * 8 + y]
                && ((x < 15 && grid[((x + 1) * 16 + z) * 8 + y])
                    || (x > 0 && grid[((x - 1) * 16 + z) * 8 + y])
                    || (z < 15 && grid[(x * 16 + (z + 1)) * 8 + y])
                    || (z > 0 && grid[(x * 16 + (z - 1)) * 8 + y])
                    || (y < 7 && grid[(x * 16 + z) * 8 + (y + 1)])
                    || (y > 0 && grid[(x * 16 + z) * 8 + (y - 1)]))
        };
        let is_liquid = |state: u16| {
            ferrite_data::blocks::state(state).is_some_and(|(name, _)| {
                matches!(
                    name,
                    "minecraft:water" | "minecraft:lava" | "minecraft:bubble_column"
                )
            })
        };
        let fluid = lake.fluid;
        for x in 0..16usize {
            for z in 0..16usize {
                for y in 0..8usize {
                    if !is_border(&grid, x, z, y) {
                        continue;
                    }
                    let p = [
                        origin[0] + x as i32,
                        origin[1] + y as i32,
                        origin[2] + z as i32,
                    ];
                    let Some(state) = self.block_at(p[0], p[1], p[2]) else {
                        return;
                    };
                    if y >= 4 && is_liquid(state) {
                        return;
                    }
                    if y < 4
                        && !ferrite_data::block_props::get(state).blocks_motion
                        && state != fluid
                    {
                        return;
                    }
                    if !self.test(&lake.can_place_feature, p) {
                        return;
                    }
                }
            }
        }
        let cave_air = self.cave_air_state();
        for x in 0..16usize {
            for z in 0..16usize {
                for y in 0..8usize {
                    if !grid[(x * 16 + z) * 8 + y] {
                        continue;
                    }
                    let p = [
                        origin[0] + x as i32,
                        origin[1] + y as i32,
                        origin[2] + z as i32,
                    ];
                    if !self.test(&lake.can_replace_with_air_or_fluid, p) {
                        continue;
                    }
                    if let Some(at) = self.index(p[0], p[1], p[2]) {
                        self.blocks[at] = if y >= 4 { cave_air } else { fluid };
                    }
                }
            }
        }
        let barrier = lake.barrier;
        if !ferrite_data::block_props::get(barrier).is_air {
            for x in 0..16usize {
                for z in 0..16usize {
                    for y in 0..8usize {
                        if !is_border(&grid, x, z, y) {
                            continue;
                        }
                        if y >= 4 && random.next_i32_bound(2) == 0 {
                            continue;
                        }
                        let p = [
                            origin[0] + x as i32,
                            origin[1] + y as i32,
                            origin[2] + z as i32,
                        ];
                        if let Some(state) = self.block_at(p[0], p[1], p[2])
                            && ferrite_data::block_props::get(state).blocks_motion
                            && self.test(&lake.can_replace_with_barrier, p)
                            && let Some(at) = self.index(p[0], p[1], p[2])
                        {
                            self.blocks[at] = barrier;
                        }
                    }
                }
            }
        }
    }

    /// `GeodeFeature.safeSetBlock`: only into the chunk being written, and not over
    /// `#features_cannot_replace`.
    fn geode_set(&mut self, g: &Geode, pos: [i32; 3], state: u16) {
        if let Some(at) = self.index(pos[0], pos[1], pos[2])
            && !g
                .cannot_replace
                .get(usize::from(self.blocks[at]))
                .copied()
                .unwrap_or(false)
        {
            self.blocks[at] = state;
        }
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
        let reachable = (x_start..=x_start + size_xz).any(|x| {
            (z_start..=z_start + size_xz)
                .any(|z| y_start <= self.host.ocean_floor(self.origin, x, z))
        });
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

struct IcebergStates {
    main_block: u16,
    air: u16,
    water: u16,
    ice: u16,
    packed_ice: u16,
    blue_ice: u16,
    snow_block: u16,
}

impl IcebergStates {
    fn load(main_block: u16) -> Self {
        let def = |name: &str| ferrite_data::blocks::default_state(name).unwrap_or(0);
        Self {
            main_block,
            air: def("minecraft:air"),
            water: def("minecraft:water"),
            ice: def("minecraft:ice"),
            packed_ice: def("minecraft:packed_ice"),
            blue_ice: def("minecraft:blue_ice"),
            snow_block: def("minecraft:snow_block"),
        }
    }

    fn is_iceberg(&self, state: u16) -> bool {
        state == self.packed_ice || state == self.snow_block || state == self.blue_ice
    }

    fn is_snow_layer(&self, state: u16) -> bool {
        ferrite_data::blocks::state(state).is_some_and(|(name, _)| name == "minecraft:snow")
    }
}

fn iceberg_ellipse_c(dy: i32, height: i32, ellipse_c: i32) -> i32 {
    let mut out = ellipse_c;
    if dy > 0 && height - dy <= 3 {
        out -= 4 - (height - dy);
    }
    out
}

fn iceberg_signed_dist_circle(
    x: i32,
    z: i32,
    center: [i32; 3],
    radius: i32,
    random: &mut WorldgenRandom,
) -> f64 {
    let f = 10.0f32 * random.next_f32().clamp(0.2, 0.8) / radius as f32;
    f64::from(f) + f64::from(x - center[0]).powi(2) + f64::from(z - center[2]).powi(2)
        - f64::from(radius).powi(2)
}

fn iceberg_signed_dist_ellipse(
    x: i32,
    z: i32,
    center: [i32; 3],
    a: i32,
    c: i32,
    angle: f64,
) -> f64 {
    let dx = f64::from(x - center[0]);
    let dz = f64::from(z - center[2]);
    let cos = angle.cos();
    let sin = angle.sin();
    ((dx * cos - dz * sin) / f64::from(a)).powi(2) + ((dx * sin + dz * cos) / f64::from(c)).powi(2)
        - 1.0
}

fn iceberg_radius_round(random: &mut WorldgenRandom, dy: i32, height: i32, radius_top: i32) -> i32 {
    let f = 3.5f32 - random.next_f32();
    let mut g = (1.0f32 - (f64::from(dy).powi(2) as f32) / (height as f32 * f)) * radius_top as f32;
    if height > 15 + random.next_i32_bound(5) {
        let j = if dy < 3 + random.next_i32_bound(6) {
            dy / 2
        } else {
            dy
        };
        g = (1.0f32 - j as f32 / (height as f32 * f * 0.4f32)) * radius_top as f32;
    }
    (g / 2.0f32).ceil() as i32
}

fn iceberg_radius_ellipse(dy: i32, height: i32, radius_top: i32) -> i32 {
    let g = (1.0f32 - (f64::from(dy).powi(2) as f32) / (height as f32)) * radius_top as f32;
    (g / 2.0f32).ceil() as i32
}

fn iceberg_radius_steep(random: &mut WorldgenRandom, dy: i32, height: i32, radius_top: i32) -> i32 {
    let f = 1.0f32 + random.next_f32() / 2.0f32;
    let g = (1.0f32 - dy as f32 / (height as f32 * f)) * radius_top as f32;
    (g / 2.0f32).ceil() as i32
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
    fn the_spring_feature_parses_its_config_and_defaults() {
        let frozen = serde_json::json!({
            "type": "minecraft:spring_feature",
            "state": {"id": "minecraft:lava", "properties": {"falling": "true"}},
            "valid_blocks": ["minecraft:packed_ice", "minecraft:snow_block"]
        });
        let parsed = spring(&frozen).expect("spring config");
        assert_eq!(parsed.rock_count, 4);
        assert_eq!(parsed.hole_count, 1);
        assert!(parsed.requires_block_below);
        assert_eq!(parsed.valid_blocks.len(), 2);
        assert!(parsed.state != 0);

        let three_sides = [
            "minecraft:air",
            "minecraft:packed_ice",
            "minecraft:packed_ice",
            "minecraft:packed_ice",
        ];
        let none = HashSet::new();
        assert!(parsed.fits(
            "minecraft:air",
            "minecraft:air",
            "minecraft:packed_ice",
            three_sides,
            &none
        ));
        // Three rock sides and one hole, but air below: the rock count drops.
        assert!(!parsed.fits(
            "minecraft:air",
            "minecraft:air",
            "minecraft:air",
            [
                "minecraft:air",
                "minecraft:stone",
                "minecraft:stone",
                "minecraft:stone"
            ],
            &none
        ));
        // The block above must be air.
        assert!(!parsed.fits(
            "minecraft:stone",
            "minecraft:air",
            "minecraft:packed_ice",
            three_sides,
            &none
        ));
    }

    #[test]
    fn very_biased_to_bottom_height_stays_in_range_and_prefers_the_bottom() {
        let json = serde_json::json!({"type":"minecraft:height_range","height":{"type":"minecraft:very_biased_to_bottom","inner":8,"min_inclusive":{"above_bottom":0},"max_inclusive":{"below_top":8}}});
        let Some(Modifier::HeightRange(Height::VeryBiasedToBottom(lo, hi, 8))) = modifier(&json)
        else {
            panic!("very biased to bottom");
        };
        assert_eq!(lo.resolve(-64, 384), -64);
        assert_eq!(hi.resolve(-64, 384), 311);
        let height = Height::VeryBiasedToBottom(lo, hi, 8);
        let mut random = WorldgenRandom::new(7);
        let mut low = 0;
        for _ in 0..4000 {
            let y = sample_height(&height, &mut random, -64, 384);
            assert!((-64..=311).contains(&y), "y {y}");
            low += usize::from(y < -40);
        }
        // A uniform draw would put about 6% of the samples below -40; this is far above that.
        assert!(low > 1200, "low {low}");
    }

    #[test]
    fn the_feature_sorter_orders_the_overworld_ore_step() {
        let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vanilla/26.3/generated");
        let root = data.join("data/minecraft");
        let report = data.join("reports/biome_parameters/minecraft/overworld.json");
        if !report.exists() {
            return;
        }
        let ores = Features::load(&root, &report, ORE_STEP).expect("ore step loads");
        assert!(
            ores.entries.len() >= 25,
            "ore features: {}",
            ores.entries.len()
        );
        let indices: Vec<usize> = ores.entries.iter().map(|e| e.index).collect();
        assert!(indices.windows(2).all(|w| w[0] < w[1]));

        let springs = Features::load(&root, &report, SPRING_STEP).expect("spring step loads");
        assert_eq!(
            springs.entries.len(),
            3,
            "spring_water, spring_lava, spring_lava_frozen"
        );
        assert!(
            springs
                .entries
                .iter()
                .all(|e| matches!(e.kind, Kind::Spring(_)))
        );
    }

    #[test]
    fn the_local_modifications_step_loads_the_amethyst_geode() {
        let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vanilla/26.3/generated");
        let root = data.join("data/minecraft");
        let report = data.join("reports/biome_parameters/minecraft/overworld.json");
        if !report.exists() {
            return;
        }
        let step =
            Features::load(&root, &report, LOCAL_MODIFICATIONS_STEP).expect("decoration step");
        assert!(step.entries.iter().any(
            |e| matches!(&e.kind, Kind::Geode(g) if g.outer_wall_distance == (4, 6)
                    && g.distribution_points == (3, 4))
        ));
        let icebergs = step
            .entries
            .iter()
            .filter(|e| matches!(e.kind, Kind::Iceberg(_)))
            .count();
        assert_eq!(icebergs, 2, "iceberg_packed and iceberg_blue");
    }

    #[test]
    fn place_iceberg_builds_above_and_below_sea_level() {
        let air = ferrite_data::blocks::default_state("minecraft:air").unwrap();
        let water = ferrite_data::blocks::default_state("minecraft:water").unwrap();
        let packed_ice = ferrite_data::blocks::default_state("minecraft:packed_ice").unwrap();
        let snow_block = ferrite_data::blocks::default_state("minecraft:snow_block").unwrap();

        struct OceanHost {
            air: u16,
            water: u16,
        }
        impl Host for OceanHost {
            fn ocean_floor(&self, _: (i32, i32), _: i32, _: i32) -> i32 {
                32
            }
            fn block(&self, _: i32, y: i32, _: i32) -> Option<u16> {
                Some(if y < 63 { self.water } else { self.air })
            }
            fn biome(&self, _: i32, _: i32, _: i32) -> String {
                "minecraft:frozen_ocean".to_owned()
            }
        }

        let mut blocks = vec![air; 128 * 256];
        for y in 0..63usize {
            for col in 0..256usize {
                blocks[y * 256 + col] = water;
            }
        }
        let host = OceanHost { air, water };
        let mut scratch = Scratch::default();
        let mut world = World {
            seed: 777,
            chunk: (0, 0),
            origin: (0, 0),
            min_y: 0,
            depth: 128,
            blocks: &mut blocks,
            host: &host,
            scratch: &mut scratch,
        };
        let mut rng = WorldgenRandom::new(12345);
        world.place_iceberg(packed_ice, &mut rng, [8, 0, 8]);
        let above = blocks[63 * 256..]
            .iter()
            .filter(|&&b| b == packed_ice || b == snow_block)
            .count();
        let below = blocks[..63 * 256]
            .iter()
            .filter(|&&b| b == packed_ice)
            .count();
        assert!(above > 0, "expected iceberg above sea level");
        assert!(below > 0, "expected iceberg keel below sea level");
    }

    #[test]
    fn the_lakes_step_loads_surface_and_underground_lava_lakes() {
        let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vanilla/26.3/generated");
        let root = data.join("data/minecraft");
        let report = data.join("reports/biome_parameters/minecraft/overworld.json");
        if !report.exists() {
            return;
        }
        let lakes = Features::load(&root, &report, LAKES_STEP).expect("lakes step loads");
        assert_eq!(
            lakes.entries.len(),
            2,
            "lake_lava_underground and lake_lava_surface"
        );
        assert!(
            lakes
                .entries
                .iter()
                .all(|e| matches!(e.kind, Kind::Lake(_)))
        );
        assert!(lakes.entries[0].index < lakes.entries[1].index);
    }

    #[test]
    fn lake_modifiers_and_predicates_parse_and_place_carves_and_aborts() {
        let scan = serde_json::json!({
            "type": "minecraft:environment_scan",
            "direction_of_search": "down",
            "max_steps": 32,
            "target_condition": {
                "type": "minecraft:all_of",
                "predicates": [
                    {"type": "minecraft:not", "predicate": {"type": "minecraft:matching_block_tag", "tag": "minecraft:air"}},
                    {"type": "minecraft:inside_world_bounds", "offset": [0, -5, 0]}
                ]
            }
        });
        assert!(matches!(
            modifier(&scan),
            Some(Modifier::EnvironmentScan {
                direction: -1,
                max_steps: 32,
                allowed: None,
                ..
            })
        ));
        let rel = serde_json::json!({
            "type": "minecraft:surface_relative_threshold_filter",
            "heightmap": "OCEAN_FLOOR_WG",
            "max_inclusive": -5
        });
        assert!(matches!(
            modifier(&rel),
            Some(Modifier::SurfaceRelativeThreshold {
                heightmap: HeightmapKind::OceanFloorWg,
                min_inclusive: i32::MIN,
                max_inclusive: -5,
            })
        ));
        let hm =
            serde_json::json!({"type": "minecraft:heightmap", "heightmap": "WORLD_SURFACE_WG"});
        assert!(matches!(
            modifier(&hm),
            Some(Modifier::Heightmap(HeightmapKind::WorldSurfaceWg))
        ));

        let dirt = ferrite_data::blocks::default_state("minecraft:dirt").unwrap();
        let lava = ferrite_data::blocks::default_state("minecraft:lava").unwrap();
        let stone = ferrite_data::blocks::default_state("minecraft:stone").unwrap();
        let cave_air = ferrite_data::blocks::default_state("minecraft:cave_air").unwrap();
        let water = ferrite_data::blocks::default_state("minecraft:water").unwrap();

        struct SolidHost(u16);
        impl Host for SolidHost {
            fn ocean_floor(&self, _: (i32, i32), _: i32, _: i32) -> i32 {
                64
            }
            fn block(&self, _: i32, _: i32, _: i32) -> Option<u16> {
                Some(self.0)
            }
            fn biome(&self, _: i32, _: i32, _: i32) -> String {
                "minecraft:plains".to_owned()
            }
        }

        let cfg = Lake {
            fluid: lava,
            barrier: stone,
            can_place_feature: Predicate::True,
            can_replace_with_air_or_fluid: Predicate::True,
            can_replace_with_barrier: Predicate::True,
        };
        let mut blocks = vec![dirt; 32 * 256];
        let host = SolidHost(dirt);
        let mut scratch = Scratch::default();
        let mut world = World {
            seed: 777,
            chunk: (0, 0),
            origin: (0, 0),
            min_y: 0,
            depth: 32,
            blocks: &mut blocks,
            host: &host,
            scratch: &mut scratch,
        };
        let mut rng = WorldgenRandom::new(42);
        world.place_lake(&cfg, &mut rng, [8, 16, 8]);
        let lava_count = blocks.iter().filter(|&&b| b == lava).count();
        let air_count = blocks.iter().filter(|&&b| b == cave_air).count();
        let rim_count = blocks.iter().filter(|&&b| b == stone).count();
        assert!(lava_count > 0, "expected lava basin");
        assert!(air_count > 0, "expected cave_air dome above lava");
        assert!(rim_count > 0, "expected stone barrier around lake");

        // Water touching the upper half must abort placement completely.
        let mut blocks_water = vec![dirt; 32 * 256];
        for y in 16..20usize {
            for z in 0..16usize {
                for x in 0..16usize {
                    blocks_water[y * 256 + z * 16 + x] = water;
                }
            }
        }
        let mut world2 = World {
            seed: 777,
            chunk: (0, 0),
            origin: (0, 0),
            min_y: 0,
            depth: 32,
            blocks: &mut blocks_water,
            host: &host,
            scratch: &mut scratch,
        };
        let mut rng2 = WorldgenRandom::new(42);
        world2.place_lake(&cfg, &mut rng2, [8, 16, 8]);
        assert_eq!(blocks_water.iter().filter(|&&b| b == lava).count(), 0);
    }
}
