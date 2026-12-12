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

use ferrite_data::block_props::FluidKind;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ferrite_worldgen::random::XoroshiroRandom;
use serde_json::Value;

use crate::game::fx::FxMap;

/// `GenerationStep.Decoration.RAW_GENERATION`.
pub(super) const RAW_GENERATION_STEP: usize = 0;
/// `GenerationStep.Decoration.LAKES`.
pub(super) const LAKES_STEP: usize = 1;
/// `GenerationStep.Decoration.LOCAL_MODIFICATIONS` (amethyst geodes, icebergs).
pub(super) const LOCAL_MODIFICATIONS_STEP: usize = 2;
/// `GenerationStep.Decoration.UNDERGROUND_STRUCTURES` (monster rooms, fossils).
pub(super) const UNDERGROUND_STRUCTURES_STEP: usize = 3;
/// `GenerationStep.Decoration.SURFACE_STRUCTURES` (blue ice, ice spikes, desert wells).
pub(super) const SURFACE_STRUCTURES_STEP: usize = 4;
/// `GenerationStep.Decoration.UNDERGROUND_ORES`.
pub(super) const ORE_STEP: usize = 6;
/// `GenerationStep.Decoration.UNDERGROUND_DECORATION`.
pub(super) const UNDERGROUND_DECORATION_STEP: usize = 7;
/// `GenerationStep.Decoration.FLUID_SPRINGS`.
pub(super) const SPRING_STEP: usize = 8;
/// `GenerationStep.Decoration.VEGETAL_DECORATION`.
pub(super) const VEGETAL_DECORATION_STEP: usize = 9;
/// `GenerationStep.Decoration.TOP_LAYER_MODIFICATION` (freeze_top_layer, end_platform).
pub(super) const TOP_LAYER_MODIFICATION_STEP: usize = 10;

/// What the features read from the world around the chunk.
pub(super) trait Host {
    /// `Heightmap.Types.OCEAN_FLOOR_WG` of a column: the first free y.
    fn ocean_floor(&self, origin: (i32, i32), x: i32, z: i32) -> i32;
    /// The terrain block of a position outside the chunk being written, if known.
    fn block(&self, x: i32, y: i32, z: i32) -> Option<u16>;
    /// The biome name at a block position.
    fn biome(&self, x: i32, y: i32, z: i32) -> String;
    /// Optional set of all biome names present in chunk `(cx, cz)`, used to skip biome-filtered
    /// features that cannot match anywhere in the 3×3 decoration neighborhood. Shared so the
    /// per-chunk set is built once and never deep-cloned by the callers.
    fn chunk_biomes(&self, _cx: i32, _cz: i32) -> Option<Arc<HashSet<String>>> {
        None
    }
    /// Optional highest non-air terrain Y for column `(x, z)` in a neighbor chunk, used to avoid
    /// scanning empty sky sections in `heightmap_at`.
    fn block_top_y(&self, _x: i32, _z: i32) -> Option<i32> {
        None
    }
}

#[derive(Debug, PartialEq)]
enum IntProvider {
    Constant(i32),
    Uniform(i32, i32),
    BiasedToBottom(i32, i32),
    Trapezoid(i32, i32, i32),
    WeightedList(Vec<(i32, IntProvider)>),
    Clamped {
        source: Box<IntProvider>,
        min: i32,
        max: i32,
    },
    /// `ClampedNormalInt`: `(int) clamp(mean + (float) gaussian * deviation, min, max)`.
    ClampedNormal {
        mean: f32,
        deviation: f32,
        min: f32,
        max: f32,
    },
}

/// A vanilla `FloatProvider`.
#[derive(Clone, Debug, PartialEq)]
enum FloatProvider {
    Constant(f32),
    /// `UniformFloat`: `[min, max)`.
    Uniform(f32, f32),
    ClampedNormal {
        mean: f32,
        deviation: f32,
        min: f32,
        max: f32,
    },
}

impl FloatProvider {
    fn sample(&self, random: &mut WorldgenRandom) -> f32 {
        match *self {
            FloatProvider::Constant(v) => v,
            FloatProvider::Uniform(min, max) => random.next_f32() * (max - min) + min,
            FloatProvider::ClampedNormal {
                mean,
                deviation,
                min,
                max,
            } => clamped_normal(random, mean, deviation, min, max),
        }
    }
}

/// `ClampedNormalFloat.sample`: `Mth.clamp(Mth.normal(random, mean, deviation), min, max)`.
fn clamped_normal(
    random: &mut WorldgenRandom,
    mean: f32,
    deviation: f32,
    min: f32,
    max: f32,
) -> f32 {
    let value = mean + random.next_gaussian() as f32 * deviation;
    if value < min { min } else { value.min(max) }
}

impl IntProvider {
    fn sample(&self, random: &mut WorldgenRandom) -> i32 {
        match self {
            IntProvider::Constant(n) => *n,
            IntProvider::Uniform(lo, hi) => between(random, *lo, *hi),
            IntProvider::BiasedToBottom(lo, hi) => {
                let bound = random.next_i32_bound(*hi - *lo + 1) + 1;
                *lo + random.next_i32_bound(bound)
            }
            IntProvider::Trapezoid(min, max, plateau) => {
                if *plateau == 0 && *max == -*min {
                    return random.next_i32_bound(*max + 1) - random.next_i32_bound(*max + 1);
                }
                let range = *max - *min;
                if *plateau >= range {
                    between(random, *min, *max)
                } else {
                    let start = (range - *plateau) / 2;
                    let end = range - start;
                    *min + between(random, 0, end) + between(random, 0, start)
                }
            }
            IntProvider::WeightedList(entries) => {
                let total: i32 = entries.iter().map(|(w, _)| *w).sum();
                if total <= 0 {
                    return 0;
                }
                let mut pick = random.next_i32_bound(total);
                for (w, prov) in entries {
                    pick -= *w;
                    if pick < 0 {
                        return prov.sample(random);
                    }
                }
                entries.last().map_or(0, |(_, p)| p.sample(random))
            }
            IntProvider::Clamped { source, min, max } => source.sample(random).clamp(*min, *max),
            IntProvider::ClampedNormal {
                mean,
                deviation,
                min,
                max,
            } => clamped_normal(random, *mean, *deviation, *min, *max) as i32,
        }
    }
}

enum Anchor {
    Absolute(i32),
    AboveBottom(i32),
    BelowTop(i32),
    /// `VerticalAnchor.aboveBottom`-style anchor relative to the dimension's sea level.
    RelativeToSeaLevel(i32),
}

impl Anchor {
    fn resolve(&self, min_y: i32, depth: i32) -> i32 {
        match *self {
            Anchor::Absolute(y) => y,
            Anchor::AboveBottom(offset) => min_y + offset,
            Anchor::BelowTop(offset) => depth - 1 + min_y - offset,
            // The Nether (0..128) has sea level 32 (lava ocean); the other dimensions 63.
            Anchor::RelativeToSeaLevel(offset) => {
                offset + if min_y == 0 && depth == 128 { 32 } else { 63 }
            }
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
    /// `OCEAN_FLOOR` without `_WG`: tracked through the whole `FEATURES` status.
    OceanFloor,
    /// `WORLD_SURFACE` without `_WG`: tracked through the whole `FEATURES` status.
    WorldSurface,
    MotionBlocking,
    MotionBlockingNoLeaves,
}

/// The `_WG` heightmaps of a chunk, taken from its bare terrain. Vanilla freezes them before the
/// `FEATURES` status writes anything: `ProtoChunk.setBlockState` only tracks the heightmaps in the
/// persisted status's `heightmapsAfter`, and from `TERRAIN` on that set is `FINAL_HEIGHTMAPS`,
/// which does not contain the `_WG` pair.
#[derive(Clone, Copy)]
pub(super) struct WorldgenHeights {
    pub(super) ocean_floor: [i32; 256],
    pub(super) world_surface: [i32; 256],
}

enum Modifier {
    Count(IntProvider),
    InSquare,
    HeightRange(Height),
    Biome,
    Rarity(i32),
    /// `heightmap` (`OCEAN_FLOOR_WG`, `WORLD_SURFACE_WG`, `MOTION_BLOCKING`, ...).
    Heightmap(HeightmapKind),
    Offset([IntProvider; 3]),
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
    NoiseThresholdCount {
        noise_level: f64,
        below_noise: i32,
        above_noise: i32,
    },
    NoiseBasedCount {
        ratio: i32,
        factor: f64,
        offset: f64,
    },
    SurfaceWaterDepth(i32),
    CountOnEveryLayer(IntProvider),
    FixedPlacement(Vec<[i32; 3]>),
    RandomlySelected(Vec<Modifier>),
    /// `CuboidPlacement`: a box from the origin, optionally only its shell faces.
    Cuboid {
        xz_size: IntProvider,
        y_size: IntProvider,
        include_edges: bool,
        include_interior: bool,
    },
    /// `RandomChancePlacement.filter`.
    RandomChance(f32),
}

/// A `BlockPredicate`, evaluated at a position plus its offset.
enum Predicate {
    True,
    Blocks(HashSet<String>, [i32; 3]),
    BlockTag(Arc<Vec<bool>>, [i32; 3]),
    Fluids(HashSet<String>, [i32; 3]),
    Solid([i32; 3]),
    InsideWorldBounds([i32; 3]),
    WouldSurvive(u16, [i32; 3]),
    HasSturdyFace([i32; 3]),
    Replaceable([i32; 3]),
    /// `HeightRangePredicate`: the tested block's own y within the resolved anchors.
    HeightRange(Anchor, Anchor),
    Not(Box<Predicate>),
    AnyOf(Vec<Predicate>),
    AllOf(Vec<Predicate>),
    /// `VolumeMatchTest`: every cell of the inclusive `min..=max` box around the tested block
    /// must satisfy the inner predicate. `desert_well` requires its 5x2x5 pit to be filled.
    VolumeMatch(Box<Predicate>, [i32; 3], [i32; 3]),
}

enum StateProvider {
    Simple(u16),
    /// `RandomBlockStateProvider`: one of a block set's default states, drawn uniformly.
    RandomBlock(Arc<Vec<u16>>),
    Rules(Vec<(Predicate, u16)>, Option<u16>),
    Weighted(Vec<(i32, u16)>),
    Noise {
        noise: Arc<ferrite_worldgen::noise::NormalNoise>,
        scale: f32,
        states: Vec<u16>,
    },
    NoiseThreshold {
        noise: Arc<ferrite_worldgen::noise::NormalNoise>,
        scale: f32,
        threshold: f32,
        high_chance: f32,
        default_state: u16,
        low_states: Vec<u16>,
        high_states: Vec<u16>,
    },
    DualNoise {
        noise: Arc<ferrite_worldgen::noise::NormalNoise>,
        scale: f32,
        slow_noise: Arc<ferrite_worldgen::noise::NormalNoise>,
        slow_scale: f32,
        variety: (i32, i32),
        states: Vec<u16>,
    },
    /// `RotatedBlockProvider`: the source state with `axis` (and `facing`) set from a direction,
    /// drawn with `Direction.getRandom` unless one is configured.
    Rotated {
        source: Box<StateProvider>,
        direction: Option<usize>,
    },
    /// `RandomizedIntStateProvider`: a source state with one integer property replaced.
    RandomizedInt {
        source: Box<StateProvider>,
        property: String,
        values: IntProvider,
    },
}

struct SubPlaced {
    modifiers: Vec<Modifier>,
    kind: Kind,
}

struct VegetationPatch {
    replaceable: Arc<Vec<bool>>,
    /// `waterlogged_vegetation_patch`: enclosed ground columns become water and only they grow
    /// vegetation (the plant feature then runs on the water cell and its block above is
    /// waterlogged when the state supports it).
    waterlogged: bool,
    ground_state: StateProvider,
    vegetation_feature: SubPlaced,
    /// `floor` = -1 (down), `ceiling` = +1 (up).
    surface_dir: i32,
    depth: IntProvider,
    extra_bottom_block_chance: f32,
    vertical_range: i32,
    vegetation_chance: f32,
    xz_radius: IntProvider,
    extra_edge_column_chance: f32,
}

/// `AbstractHugeMushroomFeature`: a stem plus a red or brown cap.
struct HugeMushroom {
    cap: StateProvider,
    stem: StateProvider,
    foliage_radius: i32,
    can_place_on: Predicate,
    /// Red caps are ringed and skip their border below the top layer; brown caps are a flat disc.
    red: bool,
}

struct BlockColumnLayer {
    height: IntProvider,
    state: StateProvider,
}

struct BlockColumn {
    /// `+1` for `up`, `-1` for `down`.
    direction: i32,
    allowed_placement: Predicate,
    prioritize_tip: bool,
    layers: Vec<BlockColumnLayer>,
}

enum FeatureSize {
    TwoLayers {
        limit: i32,
        lower_size: i32,
        upper_size: i32,
        min_clipped_height: Option<i32>,
    },
    ThreeLayers {
        limit: i32,
        upper_limit: i32,
        lower_size: i32,
        middle_size: i32,
        upper_size: i32,
        min_clipped_height: Option<i32>,
    },
}

impl FeatureSize {
    fn size_at_height(&self, tree_height: i32, y: i32) -> i32 {
        match *self {
            FeatureSize::TwoLayers {
                limit,
                lower_size,
                upper_size,
                ..
            } => {
                if y < limit {
                    lower_size
                } else {
                    upper_size
                }
            }
            FeatureSize::ThreeLayers {
                limit,
                upper_limit,
                lower_size,
                middle_size,
                upper_size,
                ..
            } => {
                if y < limit {
                    lower_size
                } else if y >= tree_height - upper_limit {
                    upper_size
                } else {
                    middle_size
                }
            }
        }
    }

    fn min_clipped_height(&self) -> Option<i32> {
        match *self {
            FeatureSize::TwoLayers {
                min_clipped_height, ..
            }
            | FeatureSize::ThreeLayers {
                min_clipped_height, ..
            } => min_clipped_height,
        }
    }
}

enum TrunkKind {
    Straight,
    Fancy,
    Forking,
    Giant,
    DarkOak,
    Bending {
        min_height_for_leaves: i32,
        bend_length: IntProvider,
    },
    Cherry {
        branch_count: IntProvider,
        branch_horizontal_length: IntProvider,
        branch_start_offset: (i32, i32),
        branch_end_offset: IntProvider,
    },
    MegaJungle,
    UpwardsBranching {
        extra_branch_steps: IntProvider,
        place_branch_prob: f32,
        extra_branch_length: IntProvider,
    },
    Poplar {
        trunk_height_above_branches: IntProvider,
        branch_amount: IntProvider,
    },
}

struct TrunkPlacer {
    kind: TrunkKind,
    base_height: i32,
    height_rand_a: i32,
    height_rand_b: i32,
}

enum FoliageKind {
    Blob {
        height: i32,
    },
    Fancy {
        height: i32,
    },
    Spruce {
        trunk_height: IntProvider,
    },
    Pine {
        height: IntProvider,
    },
    Acacia,
    DarkOak,
    Bush {
        height: i32,
    },
    MegaPine {
        crown_height: IntProvider,
    },
    Jungle {
        height: i32,
    },
    Cherry {
        height: IntProvider,
        wide_bottom_hole_chance: f32,
        corner_hole_chance: f32,
        hanging_chance: f32,
        hanging_ext_chance: f32,
    },
    RandomSpread {
        foliage_height: IntProvider,
        attempts: i32,
    },
    Poplar {
        height: IntProvider,
        side_hole_chance: f32,
    },
}

enum TreeDecorator {
    TrunkVine,
    LeaveVine(f32),
    Cocoa(f32),
    AlterGround(StateProvider),
    PlaceOnGround {
        tries: i32,
        radius: i32,
        height: i32,
        provider: StateProvider,
    },
    Beehive(f32),
    CreakingHeart(f32),
}

struct FoliagePlacer {
    radius: IntProvider,
    offset: IntProvider,
    kind: FoliageKind,
}

struct FoliageAttachment {
    pos: [i32; 3],
    radius_offset: i32,
    double_trunk: bool,
}

struct Tree {
    trunk_provider: StateProvider,
    foliage_provider: StateProvider,
    below_trunk_provider: Option<StateProvider>,
    trunk_placer: TrunkPlacer,
    foliage_placer: FoliagePlacer,
    minimum_size: FeatureSize,
    decorators: Vec<TreeDecorator>,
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

struct FallenTree {
    trunk_provider: StateProvider,
    log_length: IntProvider,
}

struct Spike {
    can_place_on: Predicate,
    can_replace: Predicate,
    state: u16,
}

struct UnderwaterMagma {
    floor_search_range: i32,
    placement_radius: i32,
    placement_probability: f32,
}

/// `SteppedColumnClusterFeature` (`small_basalt_columns`, `large_basalt_columns`).
struct SteppedColumnCluster {
    block: StateProvider,
    continue_through: Predicate,
    can_replace: Predicate,
    cannot_place_on: Arc<Vec<bool>>,
    cluster_reach: IntProvider,
    column_count: IntProvider,
    column_reach: IntProvider,
    height: IntProvider,
}

struct BlockBlob {
    can_place_on: Predicate,
    state: u16,
}

struct MultifaceGrowth {
    block: u16,
    #[allow(dead_code)]
    search_range: i32,
    can_place_on_floor: bool,
    can_place_on_ceiling: bool,
    can_place_on_wall: bool,
    chance_of_spreading: f32,
    can_be_placed_on: HashSet<String>,
}

struct ReplaceBlobs {
    target: u16,
    state: u16,
    radius: IntProvider,
}

struct RandomNeighborSpread {
    block: StateProvider,
    can_replace: Predicate,
    accepted_neighbors: HashSet<String>,
    attempts: IntProvider,
    xz_offset: IntProvider,
    y_offset: IntProvider,
}

/// The `(x, z)` offsets of `BlockPos.withinManhattan(origin, reach_x, 0, reach_z)`, in the order
/// vanilla's iterator yields them (by depth, then x, each cell followed by its mirror in z).
fn manhattan_offsets(reach_x: i32, reach_z: i32) -> Vec<[i32; 2]> {
    let mut out = Vec::new();
    let max_depth = reach_x + reach_z;
    for depth in 0..=max_depth {
        let max_x = reach_x.min(depth);
        for x in -max_x..=max_x {
            let z = depth - x.abs();
            if z <= reach_z {
                out.push([x, z]);
                if z != 0 {
                    out.push([x, -z]);
                }
            }
        }
    }
    out
}

struct DeltaFeatureCfg {
    contents: u16,
    rim: u16,
    size: IntProvider,
    rim_size: IntProvider,
}

struct HugeFungus {
    valid_base_block: u16,
    stem_state: u16,
    hat_state: u16,
    decor_state: u16,
    replaceable_blocks: Predicate,
    planted: bool,
}

struct SingleBlockPillar {
    block: StateProvider,
    can_replace: Predicate,
    direction: i32,
    chance_to_continue: f32,
    cap_feature: Option<Box<SubPlaced>>,
}

struct ProjectedPatchySquare {
    block: StateProvider,
    rule_predicate: Option<Predicate>,
    project_through: Predicate,
    max_projection_height: i32,
    size: IntProvider,
}

struct FossilCfg {
    fossil_structures: Vec<String>,
    overlay_structures: Vec<String>,
    max_empty_corners_allowed: i32,
}

struct TemplateFeatureCfg {
    templates: Vec<(i32, String)>,
}

/// The blocks shared by `SpeleothemFeature` and `SpeleothemClusterFeature`.
struct SpeleothemBlocks {
    base: u16,
    base_name: &'static str,
    pointed: u16,
    pointed_name: &'static str,
    replaceable: Arc<Vec<bool>>,
}

/// `SpeleothemFeature` (`pointed_dripstone` and the `sulfur_spike` sub-features).
struct Speleothem {
    blocks: SpeleothemBlocks,
    chance_of_taller_generation: f32,
    chance_of_directional_spread: f32,
    chance_of_spread_radius2: f32,
    chance_of_spread_radius3: f32,
}

/// `SpeleothemClusterFeature`: `dripstone_cluster` and `sulfur_spike_cluster`.
struct SpeleothemCluster {
    blocks: SpeleothemBlocks,
    floor_to_ceiling_search_range: i32,
    height: IntProvider,
    radius: IntProvider,
    max_stalagmite_stalactite_height_diff: i32,
    height_deviation: i32,
    layer_thickness: IntProvider,
    density: FloatProvider,
    wetness: FloatProvider,
    chance_at_max_dist: f32,
    max_distance_from_edge: i32,
    max_distance_from_center_height_bias: i32,
}

struct RootSystem {
    feature: Box<SubPlaced>,
    required_vertical_space_for_tree: i32,
    level_test_distance: i32,
    max_level_deviation: i32,
    root_radius: i32,
    root_placement_attempts: i32,
    root_column_max_height: i32,
    hanging_root_radius: i32,
    hanging_roots_vertical_span: i32,
    hanging_root_placement_attempts: i32,
    root_state_provider: StateProvider,
    hanging_root_state_provider: StateProvider,
    allowed_tree_position: Predicate,
}

#[derive(Clone, Copy)]
struct BiomeClimate {
    temperature: f32,
    has_precipitation: bool,
    frozen_ocean: bool,
}

enum Kind {
    Ore(Ore),
    ScatteredOre(Ore),
    Disk(Disk),
    Geode(Box<Geode>),
    Spring(Spring),
    Lake(Box<Lake>),
    Iceberg(u16),
    BlueIce,
    Spike(Box<Spike>),
    MonsterRoom,
    FreezeTopLayer,
    UnderwaterMagma(UnderwaterMagma),
    BlockBlob(Box<BlockBlob>),
    SteppedColumnCluster(Box<SteppedColumnCluster>),
    Bamboo(f32),
    Vines,
    MultifaceGrowth(Box<MultifaceGrowth>),
    Sequence(Vec<SubPlaced>),
    Overlay(Vec<SubPlaced>),
    SculkPatch {
        charge_count: i32,
        amount_per_charge: i32,
        spread_attempts: i32,
        growth_rounds: i32,
        spread_rounds: i32,
        catalyst_chance: f32,
        extra_rare_growths_min: i32,
        extra_rare_growths_max: i32,
    },
    Speleothem(Box<Speleothem>),
    SpeleothemCluster(Box<SpeleothemCluster>),
    LargeDripstone,
    RootSystem(Box<RootSystem>),
    ReplaceBlobs(ReplaceBlobs),
    RandomNeighborSpread(Box<RandomNeighborSpread>),
    DeltaFeature(DeltaFeatureCfg),
    HugeFungus(Box<HugeFungus>),
    SingleBlockPillar(Box<SingleBlockPillar>),
    ProjectedPatchySquare(Box<ProjectedPatchySquare>),
    Fossil(Box<FossilCfg>),
    Template(Box<TemplateFeatureCfg>),
    EndIsland,
    EndSpike,
    EndGateway,
    ChorusPlant,
    EndPlatform,
    SimpleBlock(Box<StateProvider>),
    /// `BlockPileFeature`.
    BlockPile(Box<StateProvider>),
    SimpleRandomSelector(Vec<SubPlaced>),
    RandomSelector {
        features: Vec<(f32, SubPlaced)>,
        default: Box<SubPlaced>,
    },
    WeightedRandomSelector(Vec<(i32, SubPlaced)>),
    RandomBooleanSelector {
        on_true: Box<SubPlaced>,
        on_false: Box<SubPlaced>,
    },
    VegetationPatch(Box<VegetationPatch>),
    HugeMushroom(Box<HugeMushroom>),
    CoralTree(Box<SubPlaced>),
    CoralClaw(Box<SubPlaced>),
    NoOp,
    BlockColumn(Box<BlockColumn>),
    Tree(Box<Tree>),
    FallenTree(Box<FallenTree>),
}

enum Rule {
    AnyOf(Vec<Rule>),
    AllOf(Vec<Rule>),
    Not(Box<Rule>),
    /// Whether each block state id is in the tag (one lookup per block instead of a name hash).
    Tag(Arc<Vec<bool>>),
    /// Exact block name match (`minecraft:block_match`, used by Nether ores).
    Block(String),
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
    modifiers: Arc<[Modifier]>,
    kind: Arc<Kind>,
    /// The biomes with this feature; `None` when every biome of the dimension has it.
    biomes: Option<HashSet<String>>,
    /// Whether the feature writes only at its origin, so neighbouring chunks never need it.
    local_only: bool,
}

/// The features of one decoration step of the overworld, in vanilla order.
pub(super) struct Features {
    step: usize,
    entries: Vec<Entry>,
    climates: Arc<HashMap<String, BiomeClimate>>,
}

/// Parsed worldgen JSON, keyed by path. Vanilla data is static for the life of the process, and
/// `load_biomes` re-reads every biome file once per decoration step, so each document is read and
/// parsed once per process.
fn read_json(path: &Path) -> Option<Value> {
    static CACHE: std::sync::OnceLock<std::sync::Mutex<HashMap<PathBuf, Arc<Value>>>> =
        std::sync::OnceLock::new();
    let cache = CACHE.get_or_init(std::sync::Mutex::default);
    if let Some(value) = cache.lock().ok().and_then(|cache| cache.get(path).cloned()) {
        return Some(Value::clone(&value));
    }
    let value: Value = serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()?;
    let value = Arc::new(value);
    if let Ok(mut cache) = cache.lock() {
        cache.insert(path.to_path_buf(), Arc::clone(&value));
    }
    Some(Value::clone(&value))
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
        "biased_to_bottom" => Some(IntProvider::BiasedToBottom(
            value["min_inclusive"].as_i64()? as i32,
            value["max_inclusive"].as_i64()? as i32,
        )),
        "trapezoid" => Some(IntProvider::Trapezoid(
            value["min"].as_i64()? as i32,
            value["max"].as_i64()? as i32,
            value["plateau"].as_i64().unwrap_or(0) as i32,
        )),
        "weighted_list" => {
            let entries = value["distribution"]
                .as_array()?
                .iter()
                .map(|e| Some((e["weight"].as_i64()? as i32, int_provider(&e["data"])?)))
                .collect::<Option<Vec<_>>>()?;
            (!entries.is_empty()).then_some(IntProvider::WeightedList(entries))
        }
        "clamped_normal" => Some(IntProvider::ClampedNormal {
            mean: value["mean"].as_f64()? as f32,
            deviation: value["deviation"].as_f64()? as f32,
            min: value["min_inclusive"].as_f64()? as f32,
            max: value["max_inclusive"].as_f64()? as f32,
        }),
        "clamped" => Some(IntProvider::Clamped {
            source: Box::new(int_provider(&value["source"])?),
            min: value["min_inclusive"].as_i64()? as i32,
            max: value["max_inclusive"].as_i64()? as i32,
        }),
        _ => None,
    }
}

fn float_provider(value: &Value) -> Option<FloatProvider> {
    if let Some(v) = value.as_f64() {
        return Some(FloatProvider::Constant(v as f32));
    }
    match value["type"].as_str()?.trim_start_matches("minecraft:") {
        "constant" => Some(FloatProvider::Constant(value["value"].as_f64()? as f32)),
        "uniform" => Some(FloatProvider::Uniform(
            value["min_inclusive"].as_f64()? as f32,
            value["max_exclusive"].as_f64()? as f32,
        )),
        "clamped_normal" => Some(FloatProvider::ClampedNormal {
            mean: value["mean"].as_f64()? as f32,
            deviation: value["deviation"].as_f64()? as f32,
            min: value["min"].as_f64()? as f32,
            max: value["max"].as_f64()? as f32,
        }),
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
    if let Some(y) = value["relative_to_sea_level"].as_i64() {
        return Some(Anchor::RelativeToSeaLevel(y as i32));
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

fn offset_array(value: &Value) -> Option<[i32; 3]> {
    let list = value.as_array()?;
    let mut out = [0; 3];
    for (slot, v) in out.iter_mut().zip(list) {
        *slot = v.as_i64()? as i32;
    }
    Some(out)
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
        "would_survive" => Some(Predicate::WouldSurvive(
            super::structure_blocks::parse_state_json(&value["state"])?,
            offset_of(value),
        )),
        "has_sturdy_face" => Some(Predicate::HasSturdyFace(offset_of(value))),
        "replaceable" => Some(Predicate::Replaceable(offset_of(value))),
        "height_range" => Some(Predicate::HeightRange(
            anchor(&value["min_inclusive"])?,
            anchor(&value["max_inclusive"])?,
        )),
        "not" => Some(Predicate::Not(Box::new(predicate(&value["predicate"])?))),
        "any_of" => Some(Predicate::AnyOf(list("predicates")?)),
        "all_of" => Some(Predicate::AllOf(list("predicates")?)),
        "volume_match" => Some(Predicate::VolumeMatch(
            Box::new(predicate(&value["match"])?),
            offset_array(&value["min"])?,
            offset_array(&value["max"])?,
        )),
        _ => None,
    }
}

fn build_normal_noise(
    seed: u64,
    value: &Value,
) -> Option<Arc<ferrite_worldgen::noise::NormalNoise>> {
    use ferrite_worldgen::random::LegacyRandom;
    let first_octave = value["base_octave"]
        .as_i64()
        .or_else(|| value["firstOctave"].as_i64())? as i32;
    if let Some(base_amp) = value["base_amplitude"].as_f64() {
        let amps: Vec<f64> = value["amplitudes"]
            .as_array()
            .map(|a| a.iter().filter_map(Value::as_f64).collect())
            .filter(|v: &Vec<f64>| !v.is_empty())
            .unwrap_or_else(|| vec![1.0]);
        return Some(Arc::new(
            ferrite_worldgen::noise::NormalNoise::with_base_amplitude(
                &mut LegacyRandom::new(seed),
                first_octave,
                &amps,
                base_amp,
            ),
        ));
    }
    let amps: Vec<f64> = value["amplitudes"]
        .as_array()?
        .iter()
        .map(Value::as_f64)
        .collect::<Option<Vec<_>>>()?;
    Some(Arc::new(ferrite_worldgen::noise::NormalNoise::new(
        &mut LegacyRandom::new(seed),
        first_octave,
        &amps,
    )))
}

fn tag_entry_id(value: &Value) -> Option<&str> {
    match value {
        Value::String(id) => Some(id),
        other => other["id"].as_str(),
    }
}

/// The default states of a block set, in the order the tag JSON lists them.
fn expand_block_tag(root: &Path, tag: &str, out: &mut Vec<u16>, depth: usize) -> Option<()> {
    if depth > 16 {
        return None;
    }
    let short = tag.strip_prefix("minecraft:").unwrap_or(tag);
    let json = read_json(&root.join(format!("tags/block/{short}.json")))?;
    for entry in json["values"].as_array()? {
        let id = tag_entry_id(entry)?;
        if let Some(nested) = id.strip_prefix('#') {
            expand_block_tag(root, nested, out, depth + 1)?;
        } else {
            out.push(ferrite_data::blocks::default_state(id)?);
        }
    }
    Some(())
}

fn block_set(root: &Path, value: &Value) -> Option<Vec<u16>> {
    let mut out = Vec::new();
    let mut add = |id: &str| -> Option<()> {
        if let Some(tag) = id.strip_prefix('#') {
            expand_block_tag(root, tag, &mut out, 0)
        } else {
            out.push(ferrite_data::blocks::default_state(id)?);
            Some(())
        }
    };
    match value {
        Value::String(id) => add(id)?,
        Value::Array(list) => {
            for entry in list {
                add(tag_entry_id(entry)?)?;
            }
        }
        _ => return None,
    }
    (!out.is_empty()).then_some(out)
}

fn state_provider(data_root: Option<&Path>, value: &Value) -> Option<StateProvider> {
    if let Some(id) = value.as_str() {
        if let Some(state) = crate::game::structure_template::parse_state(id) {
            return Some(StateProvider::Simple(state));
        }
        let short = id.strip_prefix("minecraft:").unwrap_or(id);
        let json =
            read_json(&data_root?.join(format!("worldgen/block_state_provider/{short}.json")))?;
        return state_provider(data_root, &json);
    }
    let Some(kind) = value["type"].as_str() else {
        return Some(StateProvider::Simple(
            super::structure_blocks::parse_state_json(value)?,
        ));
    };
    match kind.trim_start_matches("minecraft:") {
        "simple_state_provider" => Some(StateProvider::Simple(
            super::structure_blocks::parse_state_json(&value["state"])?,
        )),
        "rule_based" => {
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
            let fallback = if value["fallback"].is_null() {
                None
            } else {
                Some(super::structure_blocks::parse_state_json(
                    &value["fallback"],
                )?)
            };
            Some(StateProvider::Rules(rules, fallback))
        }
        "weighted" | "weighted_state_provider" => {
            let entries = value["entries"]
                .as_array()?
                .iter()
                .map(|e| {
                    Some((
                        e["weight"].as_i64()? as i32,
                        super::structure_blocks::parse_state_json(&e["data"])?,
                    ))
                })
                .collect::<Option<Vec<_>>>()?;
            (!entries.is_empty()).then_some(StateProvider::Weighted(entries))
        }
        "noise" | "noise_provider" => {
            let seed = value["seed"].as_i64()? as u64;
            let scale = value["scale"].as_f64()? as f32;
            let noise = build_normal_noise(seed, &value["noise"])?;
            let states = value["states"]
                .as_array()?
                .iter()
                .map(super::structure_blocks::parse_state_json)
                .collect::<Option<Vec<_>>>()?;
            (!states.is_empty()).then_some(StateProvider::Noise {
                noise,
                scale,
                states,
            })
        }
        "noise_threshold" | "noise_threshold_provider" => {
            let seed = value["seed"].as_i64()? as u64;
            let scale = value["scale"].as_f64()? as f32;
            let noise = build_normal_noise(seed, &value["noise"])?;
            let threshold = value["threshold"].as_f64()? as f32;
            let high_chance = value["high_chance"].as_f64()? as f32;
            let default_state = super::structure_blocks::parse_state_json(&value["default_state"])?;
            let low_states = value["low_states"]
                .as_array()?
                .iter()
                .map(super::structure_blocks::parse_state_json)
                .collect::<Option<Vec<_>>>()?;
            let high_states = value["high_states"]
                .as_array()?
                .iter()
                .map(super::structure_blocks::parse_state_json)
                .collect::<Option<Vec<_>>>()?;
            (!low_states.is_empty() && !high_states.is_empty()).then_some(
                StateProvider::NoiseThreshold {
                    noise,
                    scale,
                    threshold,
                    high_chance,
                    default_state,
                    low_states,
                    high_states,
                },
            )
        }
        "rotated" | "rotated_block_provider" => {
            let direction = match value["direction"].as_str() {
                None => None,
                Some(name) => Some(DIRECTION_NAMES.iter().position(|d| *d == name)?),
            };
            Some(StateProvider::Rotated {
                source: Box::new(state_provider(data_root, &value["state"])?),
                direction,
            })
        }
        "random_block" | "random_block_state_provider" => Some(StateProvider::RandomBlock(
            Arc::new(block_set(data_root?, &value["blocks"])?),
        )),
        "randomized_int" => Some(StateProvider::RandomizedInt {
            source: Box::new(state_provider(data_root, &value["source"])?),
            property: value["property"].as_str()?.to_owned(),
            values: int_provider(&value["values"])?,
        }),
        "dual_noise" | "dual_noise_provider" => {
            let seed = value["seed"].as_i64()? as u64;
            let scale = value["scale"].as_f64()? as f32;
            let slow_scale = value["slow_scale"].as_f64()? as f32;
            let noise = build_normal_noise(seed, &value["noise"])?;
            let slow_noise = build_normal_noise(seed, &value["slow_noise"])?;
            let variety = match &value["variety"] {
                Value::Array(arr) if arr.len() == 2 => {
                    (arr[0].as_i64()? as i32, arr[1].as_i64()? as i32)
                }
                Value::Object(map) => (
                    map.get("min_inclusive")?.as_i64()? as i32,
                    map.get("max_inclusive")?.as_i64()? as i32,
                ),
                _ => return None,
            };
            let states = value["states"]
                .as_array()?
                .iter()
                .map(super::structure_blocks::parse_state_json)
                .collect::<Option<Vec<_>>>()?;
            (!states.is_empty()).then_some(StateProvider::DualNoise {
                noise,
                scale,
                slow_noise,
                slow_scale,
                variety,
                states,
            })
        }
        _ => None,
    }
}

fn disk(data_root: Option<&Path>, value: &Value) -> Option<Disk> {
    if value["type"].as_str()? != "minecraft:disk" {
        return None;
    }
    Some(Disk {
        radius: int_provider(&value["radius"])?,
        half_height: value["half_height"].as_i64()? as i32,
        target: predicate(&value["target"])?,
        provider: state_provider(data_root, &value["state_provider"])?,
    })
}

fn heightmap_kind(name: &str) -> Option<HeightmapKind> {
    match name {
        "OCEAN_FLOOR_WG" => Some(HeightmapKind::OceanFloorWg),
        "OCEAN_FLOOR" => Some(HeightmapKind::OceanFloor),
        "WORLD_SURFACE_WG" => Some(HeightmapKind::WorldSurfaceWg),
        "WORLD_SURFACE" => Some(HeightmapKind::WorldSurface),
        "MOTION_BLOCKING" => Some(HeightmapKind::MotionBlocking),
        "MOTION_BLOCKING_NO_LEAVES" => Some(HeightmapKind::MotionBlockingNoLeaves),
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
        "offset" => {
            let axis = |k: &str| {
                if value[k].is_null() {
                    Some(IntProvider::Constant(0))
                } else {
                    int_provider(&value[k])
                }
            };
            Some(Modifier::Offset([axis("x")?, axis("y")?, axis("z")?]))
        }
        "block_predicate_filter" => Some(Modifier::Filter(predicate(&value["predicate"])?)),
        "rarity_filter" => Some(Modifier::Rarity(value["chance"].as_i64()? as i32)),
        "noise_threshold_count" => Some(Modifier::NoiseThresholdCount {
            noise_level: value["noise_level"].as_f64()?,
            below_noise: value["below_noise"].as_i64()? as i32,
            above_noise: value["above_noise"].as_i64()? as i32,
        }),
        "noise_based_count" => Some(Modifier::NoiseBasedCount {
            ratio: value["noise_to_count_ratio"].as_i64()? as i32,
            factor: value["noise_factor"].as_f64()?,
            offset: value["noise_offset"].as_f64().unwrap_or(0.0),
        }),
        "surface_water_depth_filter" => Some(Modifier::SurfaceWaterDepth(
            value["max_water_depth"].as_i64()? as i32,
        )),
        "count_on_every_layer" => Some(Modifier::CountOnEveryLayer(int_provider(&value["count"])?)),
        "cuboid" => Some(Modifier::Cuboid {
            xz_size: int_provider(&value["xz_size"])?,
            y_size: int_provider(&value["y_size"])?,
            include_edges: value["include_edges"].as_bool().unwrap_or(false),
            include_interior: value["include_interior"].as_bool().unwrap_or(false),
        }),
        "random_chance" => Some(Modifier::RandomChance(value["chance"].as_f64()? as f32)),
        "fixed_placement" => {
            let positions = value["positions"]
                .as_array()?
                .iter()
                .map(|p| {
                    let a = p.as_array()?;
                    Some([
                        a.first()?.as_i64()? as i32,
                        a.get(1)?.as_i64()? as i32,
                        a.get(2)?.as_i64()? as i32,
                    ])
                })
                .collect::<Option<Vec<_>>>()?;
            Some(Modifier::FixedPlacement(positions))
        }
        "randomly_selected" => {
            let list = value["placements"]
                .as_array()?
                .iter()
                .map(modifier)
                .collect::<Option<Vec<_>>>()?;
            (!list.is_empty()).then_some(Modifier::RandomlySelected(list))
        }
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
        "block_match" => Some(Rule::Block(value["block"].as_str()?.to_owned())),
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
        _ => default,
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

fn parse_sub_placed(data_root: &Path, value: &Value) -> Option<SubPlaced> {
    let placed = match value {
        Value::String(id) => read_json(&data_root.join(format!(
            "worldgen/placed_feature/{}.json",
            id.strip_prefix("minecraft:").unwrap_or(id)
        )))?,
        other => other.clone(),
    };
    let configured = match &placed["feature"] {
        Value::String(id) => read_json(&data_root.join(format!(
            "worldgen/feature/{}.json",
            id.strip_prefix("minecraft:").unwrap_or(id)
        )))?,
        inline => inline.clone(),
    };
    let kind = parse_kind(data_root, &configured)?;
    let modifiers = match placed["placement"].as_array() {
        Some(list) => list.iter().map(modifier).collect::<Option<Vec<_>>>()?,
        None => Vec::new(),
    };
    Some(SubPlaced { modifiers, kind })
}

fn parse_tree(data_root: &Path, value: &Value) -> Option<Tree> {
    let trunk_provider = state_provider(Some(data_root), &value["trunk_provider"])?;
    let foliage_provider = state_provider(Some(data_root), &value["foliage_provider"])?;
    let below_trunk_provider = if value["below_trunk_provider"].is_null() {
        None
    } else {
        state_provider(Some(data_root), &value["below_trunk_provider"])
    };
    let tp = &value["trunk_placer"];
    let trunk_kind = match tp["type"].as_str()?.trim_start_matches("minecraft:") {
        "straight_trunk_placer" => TrunkKind::Straight,
        "fancy_trunk_placer" => TrunkKind::Fancy,
        "forking_trunk_placer" => TrunkKind::Forking,
        "giant_trunk_placer" => TrunkKind::Giant,
        "dark_oak_trunk_placer" => TrunkKind::DarkOak,
        "bending_trunk_placer" => TrunkKind::Bending {
            min_height_for_leaves: tp["min_height_for_leaves"].as_i64().unwrap_or(1) as i32,
            bend_length: int_provider(&tp["bend_length"])?,
        },
        "cherry_trunk_placer" => {
            let start = &tp["branch_start_offset_from_top"];
            TrunkKind::Cherry {
                branch_count: int_provider(&tp["branch_count"])?,
                branch_horizontal_length: int_provider(&tp["branch_horizontal_length"])?,
                branch_start_offset: (
                    start["min_inclusive"].as_i64()? as i32,
                    start["max_inclusive"].as_i64()? as i32,
                ),
                branch_end_offset: int_provider(&tp["branch_end_offset_from_top"])?,
            }
        }
        "mega_jungle_trunk_placer" => TrunkKind::MegaJungle,
        "upwards_branching_trunk_placer" => TrunkKind::UpwardsBranching {
            extra_branch_steps: int_provider(&tp["extra_branch_steps"])?,
            place_branch_prob: tp["place_branch_per_log_probability"].as_f64()? as f32,
            extra_branch_length: int_provider(&tp["extra_branch_length"])?,
        },
        "poplar_trunk_placer" => TrunkKind::Poplar {
            trunk_height_above_branches: int_provider(&tp["trunk_height_above_branches"])?,
            branch_amount: int_provider(&tp["branch_amount"])?,
        },
        _ => return None,
    };
    let trunk_placer = TrunkPlacer {
        kind: trunk_kind,
        base_height: tp["base_height"].as_i64()? as i32,
        height_rand_a: tp["height_rand_a"].as_i64()? as i32,
        height_rand_b: tp["height_rand_b"].as_i64()? as i32,
    };
    let fp = &value["foliage_placer"];
    let radius = int_provider(&fp["radius"])?;
    let offset = int_provider(&fp["offset"])?;
    let foliage_kind = match fp["type"].as_str()?.trim_start_matches("minecraft:") {
        "blob_foliage_placer" => FoliageKind::Blob {
            height: fp["height"].as_i64()? as i32,
        },
        "fancy_foliage_placer" => FoliageKind::Fancy {
            height: fp["height"].as_i64()? as i32,
        },
        "spruce_foliage_placer" => FoliageKind::Spruce {
            trunk_height: int_provider(&fp["trunk_height"])?,
        },
        "pine_foliage_placer" => FoliageKind::Pine {
            height: int_provider(&fp["height"])?,
        },
        "acacia_foliage_placer" => FoliageKind::Acacia,
        "dark_oak_foliage_placer" => FoliageKind::DarkOak,
        "bush_foliage_placer" => FoliageKind::Bush {
            height: fp["height"].as_i64()? as i32,
        },
        "mega_pine_foliage_placer" => FoliageKind::MegaPine {
            crown_height: int_provider(&fp["crown_height"])?,
        },
        "jungle_foliage_placer" => FoliageKind::Jungle {
            height: fp["height"].as_i64()? as i32,
        },
        "cherry_foliage_placer" => FoliageKind::Cherry {
            height: int_provider(&fp["height"])?,
            wide_bottom_hole_chance: fp["wide_bottom_layer_hole_chance"].as_f64()? as f32,
            corner_hole_chance: fp["corner_hole_chance"].as_f64()? as f32,
            hanging_chance: fp["hanging_leaves_chance"].as_f64()? as f32,
            hanging_ext_chance: fp["hanging_leaves_extension_chance"].as_f64()? as f32,
        },
        "random_spread_foliage_placer" => FoliageKind::RandomSpread {
            foliage_height: int_provider(&fp["foliage_height"])?,
            attempts: fp["leaf_placement_attempts"].as_i64()? as i32,
        },
        "poplar_foliage_placer" => FoliageKind::Poplar {
            height: int_provider(&fp["height"])?,
            side_hole_chance: fp["side_hole_chance"].as_f64()? as f32,
        },
        _ => return None,
    };
    let foliage_placer = FoliagePlacer {
        radius,
        offset,
        kind: foliage_kind,
    };
    let ms = &value["minimum_size"];
    let min_clipped = ms["min_clipped_height"].as_i64().map(|v| v as i32);
    let minimum_size = match ms["type"].as_str()?.trim_start_matches("minecraft:") {
        "two_layers_feature_size" => FeatureSize::TwoLayers {
            limit: ms["limit"].as_i64().unwrap_or(1) as i32,
            lower_size: ms["lower_size"].as_i64().unwrap_or(0) as i32,
            upper_size: ms["upper_size"].as_i64().unwrap_or(1) as i32,
            min_clipped_height: min_clipped,
        },
        "three_layers_feature_size" => FeatureSize::ThreeLayers {
            limit: ms["limit"].as_i64().unwrap_or(1) as i32,
            upper_limit: ms["upper_limit"].as_i64().unwrap_or(1) as i32,
            lower_size: ms["lower_size"].as_i64().unwrap_or(0) as i32,
            middle_size: ms["middle_size"].as_i64().unwrap_or(1) as i32,
            upper_size: ms["upper_size"].as_i64().unwrap_or(1) as i32,
            min_clipped_height: min_clipped,
        },
        _ => return None,
    };
    let decorators = value["decorators"]
        .as_array()
        .map(|list| {
            list.iter()
                .filter_map(
                    |d| match d["type"].as_str()?.trim_start_matches("minecraft:") {
                        "trunk_vine" => Some(TreeDecorator::TrunkVine),
                        "leave_vine" => {
                            Some(TreeDecorator::LeaveVine(d["probability"].as_f64()? as f32))
                        }
                        "cocoa" => Some(TreeDecorator::Cocoa(d["probability"].as_f64()? as f32)),
                        "alter_ground" => Some(TreeDecorator::AlterGround(state_provider(
                            Some(data_root),
                            &d["provider"],
                        )?)),
                        "place_on_ground" => Some(TreeDecorator::PlaceOnGround {
                            tries: d["tries"].as_i64().unwrap_or(128) as i32,
                            radius: d["radius"].as_i64().unwrap_or(2) as i32,
                            height: d["height"].as_i64().unwrap_or(1) as i32,
                            provider: state_provider(Some(data_root), &d["block_state_provider"])?,
                        }),
                        "beehive" => {
                            Some(TreeDecorator::Beehive(d["probability"].as_f64()? as f32))
                        }
                        "creaking_heart" => Some(TreeDecorator::CreakingHeart(
                            d["probability"].as_f64()? as f32,
                        )),
                        _ => None,
                    },
                )
                .collect()
        })
        .unwrap_or_default();
    Some(Tree {
        trunk_provider,
        foliage_provider,
        below_trunk_provider,
        trunk_placer,
        foliage_placer,
        minimum_size,
        decorators,
    })
}

fn speleothem_blocks(value: &Value) -> Option<SpeleothemBlocks> {
    let base = super::structure_blocks::parse_state_json(&value["base_block"])?;
    let pointed = super::structure_blocks::parse_state_json(&value["pointed_block"])?;
    let name = |state: u16| ferrite_data::blocks::state(state).map(|(name, _)| name);
    Some(SpeleothemBlocks {
        base,
        base_name: name(base)?,
        pointed,
        pointed_name: name(pointed)?,
        replaceable: tag_bitmap(value["replaceable_blocks"].as_str()?)?,
    })
}

/// A placed feature file (`worldgen/placed_feature/<short>.json`): its modifiers and feature,
/// shared by every biome that names it and memoised per data root.
fn parse_placed(data_root: &Path, short: &str) -> Option<(Arc<[Modifier]>, Arc<Kind>)> {
    type Cache = std::sync::Mutex<HashMap<(PathBuf, String), (Arc<[Modifier]>, Arc<Kind>)>>;
    static CACHE: std::sync::OnceLock<Cache> = std::sync::OnceLock::new();
    // The 2,726 biome entries name only 211 distinct placed features (2026-12-05), and the
    // decoration steps load the same ones again, so parsing each file once removes almost all of
    // the startup cost: `every_biome_feature_parses` spent 96.6 s in here for 2,726 calls.
    let key = (data_root.to_path_buf(), short.to_owned());
    let cache = CACHE.get_or_init(Default::default);
    if let Some((modifiers, kind)) = cache
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&key)
        .cloned()
    {
        return Some((modifiers, kind));
    }
    let (modifiers, kind) = parse_placed_uncached(data_root, short)?;
    let loaded = (Arc::from(modifiers), Arc::new(kind));
    cache
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(key, loaded.clone());
    Some(loaded)
}

fn parse_placed_uncached(data_root: &Path, short: &str) -> Option<(Vec<Modifier>, Kind)> {
    let placed = read_json(&data_root.join(format!("worldgen/placed_feature/{short}.json")))?;
    let configured = match &placed["feature"] {
        Value::String(id) => read_json(&data_root.join(format!(
            "worldgen/feature/{}.json",
            id.strip_prefix("minecraft:").unwrap_or(id)
        ))),
        inline => Some(inline.clone()),
    };
    let kind = parse_kind(data_root, configured.as_ref()?)?;
    let modifiers = placed["placement"]
        .as_array()
        .and_then(|list| list.iter().map(modifier).collect::<Option<Vec<_>>>())?;
    Some((modifiers, kind))
}

/// One placed feature that is not part of a biome's decoration step: what a
/// `feature_pool_element` of a jigsaw structure runs (`PlacedFeature.place`).
pub(super) struct StandaloneFeature {
    modifiers: Arc<[Modifier]>,
    kind: Arc<Kind>,
}

impl StandaloneFeature {
    /// Loads `id` (a placed feature name such as `minecraft:pile_hay`), memoised per data root.
    /// `None` when the file is missing or a config or modifier is not ported.
    pub(super) fn load(data_root: &Path, id: &str) -> Option<Arc<Self>> {
        type Cache = std::sync::Mutex<HashMap<(PathBuf, String), Option<Arc<StandaloneFeature>>>>;
        static CACHE: std::sync::OnceLock<Cache> = std::sync::OnceLock::new();
        let short = id.strip_prefix("minecraft:").unwrap_or(id).to_owned();
        let key = (data_root.to_path_buf(), short);
        let cache = CACHE.get_or_init(Default::default);
        if let Some(hit) = cache.lock().unwrap_or_else(|e| e.into_inner()).get(&key) {
            return hit.clone();
        }
        let loaded = parse_placed(data_root, &key.1)
            .map(|(modifiers, kind)| Arc::new(Self { modifiers, kind }));
        cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(key, loaded.clone());
        loaded
    }
}

/// The biome's `BiomeGenerationSettings.getBoneMealFeatures`: every placed feature of the biome in
/// the order its JSON lists them (all steps, not the decoration's sorted order), mapped to the
/// configured feature it places, keeping only the features in
/// `FeatureTags.CAN_SPAWN_FROM_BONE_MEAL`. `data_root` is `.../data/minecraft`. Memoised per
/// data root and biome.
pub(super) fn bone_meal_features(data_root: &Path, biome: &str) -> Vec<String> {
    type Cache = std::sync::Mutex<HashMap<(PathBuf, String), Arc<[String]>>>;
    static CACHE: std::sync::OnceLock<Cache> = std::sync::OnceLock::new();
    let short = biome.strip_prefix("minecraft:").unwrap_or(biome).to_owned();
    let key = (data_root.to_path_buf(), short.clone());
    let cache = CACHE.get_or_init(Default::default);
    if let Some(hit) = cache.lock().unwrap_or_else(|e| e.into_inner()).get(&key) {
        return hit.to_vec();
    }
    let loaded: Arc<[String]> = load_bone_meal_features(data_root, &short)
        .unwrap_or_default()
        .into();
    cache
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(key, Arc::clone(&loaded));
    loaded.to_vec()
}

fn load_bone_meal_features(data_root: &Path, short: &str) -> Option<Vec<String>> {
    let tag = read_json(&data_root.join("tags/worldgen/feature/can_spawn_from_bone_meal.json"))?;
    let tag: HashSet<&str> = tag["values"]
        .as_array()?
        .iter()
        .filter_map(Value::as_str)
        .collect();
    let biome = read_json(&data_root.join(format!("worldgen/biome/{short}.json")))?;
    let mut features = Vec::new();
    for step in biome["features"].as_array()? {
        for placed in step.as_array()? {
            let id = placed.as_str()?;
            let placed = id.strip_prefix("minecraft:").unwrap_or(id);
            let Some(json) =
                read_json(&data_root.join(format!("worldgen/placed_feature/{placed}.json")))
            else {
                continue;
            };
            if let Some(feature) = json["feature"].as_str()
                && tag.contains(feature)
            {
                features.push(feature.to_owned());
            }
        }
    }
    Some(features)
}

/// `Feature.place` for one bone-meal feature against a live world. Vanilla calls the configured
/// feature directly, without placement modifiers. Every feature in the tag is a `simple_block`
/// flower, so this runs the shared `SimpleBlockFeature` port against a far-away chunk buffer: all
/// reads and writes go through the live `host` and the returned overlay.
pub(super) fn place_bone_meal_feature(
    data_root: &Path,
    feature: &str,
    host: &dyn Host,
    pos: [i32; 3],
    min_y: i32,
    depth: i32,
    seed: u64,
) -> Vec<([i32; 3], u16)> {
    let short = feature.strip_prefix("minecraft:").unwrap_or(feature);
    let Some(json) = read_json(&data_root.join(format!("worldgen/feature/{short}.json"))) else {
        return Vec::new();
    };
    let Some(Kind::SimpleBlock(provider)) = parse_kind(data_root, &json) else {
        return Vec::new();
    };
    let mut blocks = vec![0u16; 256];
    let mut scratch = Scratch::default();
    let mut overlay = FxMap::default();
    let mut world = World {
        seed,
        // Off the target chunk: the whole placement goes through `host` and `overlay`.
        chunk: (i32::MAX / 32, i32::MAX / 32),
        origin: (0, 0),
        min_y,
        depth,
        blocks: &mut blocks,
        host,
        frozen: None,
        scratch: &mut scratch,
        climates: &HashMap::new(),
        overlay: &mut overlay,
    };
    let mut random = WorldgenRandom::new(seed);
    world.place_simple_block(&provider, &mut random, pos);
    overlay.into_iter().collect()
}

fn parse_kind(data_root: &Path, value: &Value) -> Option<Kind> {
    let ty = value["type"].as_str()?.trim_start_matches("minecraft:");
    match ty {
        "ore" => ore(value).map(Kind::Ore),
        "disk" => disk(Some(data_root), value).map(Kind::Disk),
        "geode" => geode(value).map(|g| Kind::Geode(Box::new(g))),
        "spring_feature" => spring(value).map(Kind::Spring),
        "lake" => lake(value).map(|l| Kind::Lake(Box::new(l))),
        "iceberg" => iceberg(value).map(Kind::Iceberg),
        "simple_block" => Some(Kind::SimpleBlock(Box::new(state_provider(
            Some(data_root),
            &value["to_place"],
        )?))),
        "block_pile" => Some(Kind::BlockPile(Box::new(state_provider(
            Some(data_root),
            &value["state_provider"],
        )?))),
        "simple_random_selector" => {
            let list = value["features"]
                .as_array()?
                .iter()
                .map(|v| parse_sub_placed(data_root, v))
                .collect::<Option<Vec<_>>>()?;
            (!list.is_empty()).then_some(Kind::SimpleRandomSelector(list))
        }
        "random_selector" => {
            let features = value["features"]
                .as_array()?
                .iter()
                .map(|e| {
                    Some((
                        e["chance"].as_f64()? as f32,
                        parse_sub_placed(data_root, &e["feature"])?,
                    ))
                })
                .collect::<Option<Vec<_>>>()?;
            let default = Box::new(parse_sub_placed(data_root, &value["default"])?);
            Some(Kind::RandomSelector { features, default })
        }
        "weighted_random_selector" => {
            let entries = value["features"]
                .as_array()?
                .iter()
                .map(|e| {
                    Some((
                        e["weight"].as_i64()? as i32,
                        parse_sub_placed(data_root, &e["data"])?,
                    ))
                })
                .collect::<Option<Vec<_>>>()?;
            (!entries.is_empty()).then_some(Kind::WeightedRandomSelector(entries))
        }
        "random_boolean_selector" => Some(Kind::RandomBooleanSelector {
            on_true: Box::new(parse_sub_placed(data_root, &value["feature_true"])?),
            on_false: Box::new(parse_sub_placed(data_root, &value["feature_false"])?),
        }),
        "vegetation_patch" | "waterlogged_vegetation_patch" => {
            let replaceable = tag_bitmap(value["replaceable"].as_str()?)?;
            let ground_state = state_provider(Some(data_root), &value["ground_state"])?;
            let vegetation_feature = parse_sub_placed(data_root, &value["vegetation_feature"])?;
            let surface_dir = match value["surface"].as_str()? {
                "floor" => -1,
                "ceiling" => 1,
                _ => return None,
            };
            Some(Kind::VegetationPatch(Box::new(VegetationPatch {
                replaceable,
                waterlogged: ty == "waterlogged_vegetation_patch",
                ground_state,
                vegetation_feature,
                surface_dir,
                depth: int_provider(&value["depth"])?,
                extra_bottom_block_chance: value["extra_bottom_block_chance"].as_f64()? as f32,
                vertical_range: value["vertical_range"].as_i64()? as i32,
                vegetation_chance: value["vegetation_chance"].as_f64()? as f32,
                xz_radius: int_provider(&value["xz_radius"])?,
                extra_edge_column_chance: value["extra_edge_column_chance"].as_f64()? as f32,
            })))
        }
        "block_column" => {
            let direction = match value["direction"].as_str()? {
                "up" => 1,
                "down" => -1,
                _ => return None,
            };
            let allowed_placement = predicate(&value["allowed_placement"])?;
            let prioritize_tip = value["prioritize_tip"].as_bool().unwrap_or(false);
            let layers = value["layers"]
                .as_array()?
                .iter()
                .map(|l| {
                    Some(BlockColumnLayer {
                        height: int_provider(&l["height"])?,
                        state: state_provider(Some(data_root), &l["provider"])?,
                    })
                })
                .collect::<Option<Vec<_>>>()?;
            Some(Kind::BlockColumn(Box::new(BlockColumn {
                direction,
                allowed_placement,
                prioritize_tip,
                layers,
            })))
        }
        "tree" => parse_tree(data_root, value).map(|t| Kind::Tree(Box::new(t))),
        "fallen_tree" => Some(Kind::FallenTree(Box::new(FallenTree {
            trunk_provider: state_provider(Some(data_root), &value["trunk_provider"])?,
            log_length: int_provider(&value["log_length"])?,
        }))),
        "blue_ice" => Some(Kind::BlueIce),
        "spike" => Some(Kind::Spike(Box::new(Spike {
            can_place_on: predicate(&value["can_place_on"])?,
            can_replace: predicate(&value["can_replace"])?,
            state: super::structure_blocks::parse_state_json(&value["state"])?,
        }))),
        "monster_room" => Some(Kind::MonsterRoom),
        "freeze_top_layer" => Some(Kind::FreezeTopLayer),
        "scattered_ore" => ore_config(value).map(Kind::ScatteredOre),
        "underwater_magma" => Some(Kind::UnderwaterMagma(UnderwaterMagma {
            floor_search_range: value["floor_search_range"].as_i64().unwrap_or(5) as i32,
            placement_radius: value["placement_radius_around_floor"].as_i64().unwrap_or(1) as i32,
            placement_probability: value["placement_probability_per_valid_position"]
                .as_f64()
                .unwrap_or(0.5) as f32,
        })),
        "stepped_column_cluster" => {
            Some(Kind::SteppedColumnCluster(Box::new(SteppedColumnCluster {
                block: state_provider(Some(data_root), &value["block"])?,
                continue_through: predicate(&value["continue_through"])?,
                can_replace: predicate(&value["can_replace"])?,
                cannot_place_on: tag_bitmap(value["cannot_place_on"].as_str()?)?,
                cluster_reach: int_provider(&value["cluster_reach"])?,
                column_count: int_provider(&value["column_count"])?,
                column_reach: int_provider(&value["column_reach"])?,
                height: int_provider(&value["height"])?,
            })))
        }
        "block_blob" => Some(Kind::BlockBlob(Box::new(BlockBlob {
            can_place_on: predicate(&value["can_place_on"]).unwrap_or(Predicate::True),
            state: super::structure_blocks::parse_state_json(&value["state"])?,
        }))),
        "bamboo" => Some(Kind::Bamboo(
            value["probability"].as_f64().unwrap_or(0.0) as f32
        )),
        "vines" => Some(Kind::Vines),
        "multiface_growth" => {
            let block = super::structure_blocks::parse_state_json(&value["block"])?;
            let can_be_placed_on = name_set(&value["can_be_placed_on"]).unwrap_or_default();
            Some(Kind::MultifaceGrowth(Box::new(MultifaceGrowth {
                block,
                search_range: value["search_range"].as_i64().unwrap_or(10) as i32,
                can_place_on_floor: value["can_place_on_floor"].as_bool().unwrap_or(false),
                can_place_on_ceiling: value["can_place_on_ceiling"].as_bool().unwrap_or(false),
                can_place_on_wall: value["can_place_on_wall"].as_bool().unwrap_or(false),
                chance_of_spreading: value["chance_of_spreading"].as_f64().unwrap_or(0.5) as f32,
                can_be_placed_on,
            })))
        }
        "sequence" => {
            let subs: Vec<SubPlaced> = value["features"]
                .as_array()?
                .iter()
                .filter_map(|v| parse_sub_placed(data_root, v))
                .collect();
            (!subs.is_empty()).then_some(Kind::Sequence(subs))
        }
        "overlay" => {
            let subs: Vec<SubPlaced> = value["features"]
                .as_array()?
                .iter()
                .filter_map(|v| parse_sub_placed(data_root, v))
                .collect();
            (!subs.is_empty()).then_some(Kind::Overlay(subs))
        }
        "sculk_patch" => {
            let extra = &value["extra_rare_growths"];
            let (extra_min, extra_max) = if let Some(n) = extra.as_i64() {
                (n as i32, n as i32)
            } else if let Some(obj) = extra.as_object() {
                let min = obj
                    .get("min_inclusive")
                    .and_then(|v| v.as_i64())
                    .unwrap_or(0) as i32;
                let max = obj
                    .get("max_inclusive")
                    .and_then(|v| v.as_i64())
                    .unwrap_or(min as i64) as i32;
                (min, max.max(min))
            } else {
                (0, 0)
            };
            Some(Kind::SculkPatch {
                charge_count: value["charge_count"].as_i64().unwrap_or(10) as i32,
                amount_per_charge: value["amount_per_charge"].as_i64().unwrap_or(32) as i32,
                spread_attempts: value["spread_attempts"].as_i64().unwrap_or(64) as i32,
                growth_rounds: value["growth_rounds"].as_i64().unwrap_or(0) as i32,
                spread_rounds: value["spread_rounds"].as_i64().unwrap_or(1) as i32,
                catalyst_chance: value["catalyst_chance"].as_f64().unwrap_or(0.5) as f32,
                extra_rare_growths_min: extra_min,
                extra_rare_growths_max: extra_max,
            })
        }
        "speleothem" => Some(Kind::Speleothem(Box::new(Speleothem {
            blocks: speleothem_blocks(value)?,
            chance_of_taller_generation: value["chance_of_taller_generation"]
                .as_f64()
                .unwrap_or(0.2) as f32,
            chance_of_directional_spread: value["chance_of_directional_spread"]
                .as_f64()
                .unwrap_or(0.7) as f32,
            chance_of_spread_radius2: value["chance_of_spread_radius2"].as_f64().unwrap_or(0.5)
                as f32,
            chance_of_spread_radius3: value["chance_of_spread_radius3"].as_f64().unwrap_or(0.5)
                as f32,
        }))),
        "speleothem_cluster" => Some(Kind::SpeleothemCluster(Box::new(SpeleothemCluster {
            blocks: speleothem_blocks(value)?,
            floor_to_ceiling_search_range: value["floor_to_ceiling_search_range"].as_i64()? as i32,
            height: int_provider(&value["height"])?,
            radius: int_provider(&value["radius"])?,
            max_stalagmite_stalactite_height_diff: value["max_stalagmite_stalactite_height_diff"]
                .as_i64()? as i32,
            height_deviation: value["height_deviation"].as_i64()? as i32,
            layer_thickness: int_provider(&value["speleothem_block_layer_thickness"])?,
            density: float_provider(&value["density"])?,
            wetness: float_provider(&value["wetness"])?,
            chance_at_max_dist: value["chance_of_speleothem_at_max_distance_from_center"]
                .as_f64()? as f32,
            max_distance_from_edge: value["max_distance_from_edge_affecting_chance_of_speleothem"]
                .as_i64()? as i32,
            max_distance_from_center_height_bias:
                value["max_distance_from_center_affecting_height_bias"].as_i64()? as i32,
        }))),
        "large_dripstone" => Some(Kind::LargeDripstone),
        "root_system" => {
            let feature = parse_sub_placed(data_root, &value["feature"])?;
            let root_state_provider =
                state_provider(Some(data_root), &value["root_state_provider"])?;
            let hanging_root_state_provider =
                state_provider(Some(data_root), &value["hanging_root_state_provider"])?;
            let allowed_tree_position =
                predicate(&value["allowed_tree_position"]).unwrap_or(Predicate::True);
            Some(Kind::RootSystem(Box::new(RootSystem {
                feature: Box::new(feature),
                required_vertical_space_for_tree: value["required_vertical_space_for_tree"]
                    .as_i64()
                    .unwrap_or(3) as i32,
                level_test_distance: value["level_test_distance"].as_i64().unwrap_or(0) as i32,
                max_level_deviation: value["max_level_deviation"].as_i64().unwrap_or(0) as i32,
                root_radius: value["root_radius"].as_i64().unwrap_or(3) as i32,
                root_placement_attempts: value["root_placement_attempts"].as_i64().unwrap_or(20)
                    as i32,
                root_column_max_height: value["root_column_max_height"].as_i64().unwrap_or(100)
                    as i32,
                hanging_root_radius: value["hanging_root_radius"].as_i64().unwrap_or(3) as i32,
                hanging_roots_vertical_span: value["hanging_roots_vertical_span"]
                    .as_i64()
                    .unwrap_or(2) as i32,
                hanging_root_placement_attempts: value["hanging_root_placement_attempts"]
                    .as_i64()
                    .unwrap_or(20) as i32,
                root_state_provider,
                hanging_root_state_provider,
                allowed_tree_position,
            })))
        }
        "netherrack_replace_blobs" => Some(Kind::ReplaceBlobs(ReplaceBlobs {
            target: super::structure_blocks::parse_state_json(&value["target"])?,
            state: super::structure_blocks::parse_state_json(&value["state"])?,
            radius: int_provider(&value["radius"])?,
        })),
        "random_neighbor_spread" => {
            Some(Kind::RandomNeighborSpread(Box::new(RandomNeighborSpread {
                block: state_provider(Some(data_root), &value["block"])?,
                can_replace: predicate(&value["can_replace"]).unwrap_or(Predicate::True),
                accepted_neighbors: name_set(&value["accepted_neighbors"]).unwrap_or_default(),
                attempts: int_provider(&value["attempts"])?,
                xz_offset: int_provider(&value["xz_offset"])?,
                y_offset: int_provider(&value["y_offset"])?,
            })))
        }
        "delta_feature" => Some(Kind::DeltaFeature(DeltaFeatureCfg {
            contents: super::structure_blocks::parse_state_json(&value["contents"])?,
            rim: super::structure_blocks::parse_state_json(&value["rim"])?,
            size: int_provider(&value["size"])?,
            rim_size: int_provider(&value["rim_size"])?,
        })),
        "huge_fungus" => Some(Kind::HugeFungus(Box::new(HugeFungus {
            valid_base_block: super::structure_blocks::parse_state_json(
                &value["valid_base_block"],
            )?,
            stem_state: super::structure_blocks::parse_state_json(&value["stem_state"])?,
            hat_state: super::structure_blocks::parse_state_json(&value["hat_state"])?,
            decor_state: super::structure_blocks::parse_state_json(&value["decor_state"])?,
            replaceable_blocks: predicate(&value["replaceable_blocks"]).unwrap_or(Predicate::True),
            planted: value["planted"].as_bool().unwrap_or(false),
        }))),
        "single_block_pillar" => Some(Kind::SingleBlockPillar(Box::new(SingleBlockPillar {
            block: state_provider(Some(data_root), &value["block"])?,
            can_replace: predicate(&value["can_replace"]).unwrap_or(Predicate::True),
            direction: match value["direction"].as_str().unwrap_or("up") {
                "down" => -1,
                _ => 1,
            },
            chance_to_continue: value["chance_to_continue"].as_f64().unwrap_or(1.0) as f32,
            cap_feature: value
                .get("cap_feature")
                .and_then(|v| parse_sub_placed(data_root, v))
                .map(Box::new),
        }))),
        "projected_random_patchy_square" => {
            let block_val = &value["block"];
            let (block, rule_predicate) =
                if block_val["type"].as_str() == Some("minecraft:rule_based") {
                    let first = block_val["rules"].as_array()?.first()?;
                    let then_p = state_provider(Some(data_root), first.get("then")?)?;
                    let cond = first.get("if_true").and_then(predicate);
                    (then_p, cond)
                } else {
                    (state_provider(Some(data_root), block_val)?, None)
                };
            Some(Kind::ProjectedPatchySquare(Box::new(
                ProjectedPatchySquare {
                    block,
                    rule_predicate,
                    project_through: predicate(&value["project_through"])
                        .unwrap_or(Predicate::True),
                    max_projection_height: value["max_projection_height"].as_i64().unwrap_or(3)
                        as i32,
                    size: int_provider(&value["size"]).unwrap_or(IntProvider::Constant(3)),
                },
            )))
        }
        "fossil" => {
            let strs = |k: &str| -> Option<Vec<String>> {
                value[k]
                    .as_array()?
                    .iter()
                    .map(|v| v.as_str().map(str::to_owned))
                    .collect()
            };
            Some(Kind::Fossil(Box::new(FossilCfg {
                fossil_structures: strs("fossil_structures")?,
                overlay_structures: strs("overlay_structures").unwrap_or_default(),
                max_empty_corners_allowed: value["max_empty_corners_allowed"].as_i64().unwrap_or(4)
                    as i32,
            })))
        }
        "template" => {
            let templates = value["templates"]
                .as_array()?
                .iter()
                .map(|e| {
                    let w = e["weight"].as_i64().unwrap_or(1) as i32;
                    let id = e["data"]["id"].as_str()?.to_owned();
                    Some((w, id))
                })
                .collect::<Option<Vec<_>>>()?;
            (!templates.is_empty())
                .then_some(Kind::Template(Box::new(TemplateFeatureCfg { templates })))
        }
        "end_island" => Some(Kind::EndIsland),
        "end_spike" => Some(Kind::EndSpike),
        "end_gateway" => Some(Kind::EndGateway),
        "chorus_plant" => Some(Kind::ChorusPlant),
        "end_platform" | "void_start_platform" => Some(Kind::EndPlatform),
        "huge_red_mushroom" | "huge_brown_mushroom" => {
            Some(Kind::HugeMushroom(Box::new(HugeMushroom {
                cap: state_provider(Some(data_root), &value["cap_provider"])?,
                stem: state_provider(Some(data_root), &value["stem_provider"])?,
                foliage_radius: value["foliage_radius"].as_i64().unwrap_or(2) as i32,
                can_place_on: predicate(&value["can_place_on"])?,
                red: ty == "huge_red_mushroom",
            })))
        }
        "coral_tree" => Some(Kind::CoralTree(Box::new(parse_sub_placed(
            data_root,
            &value["feature"],
        )?))),
        "coral_claw" => Some(Kind::CoralClaw(Box::new(parse_sub_placed(
            data_root,
            &value["feature"],
        )?))),
        "no_op" => Some(Kind::NoOp),
        _ => None,
    }
}

fn ore(value: &Value) -> Option<Ore> {
    if value["type"].as_str()? != "minecraft:ore" {
        return None;
    }
    ore_config(value)
}

fn ore_config(value: &Value) -> Option<Ore> {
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
pub(super) struct WorldgenRandom(XoroshiroRandom, Option<f64>);

impl WorldgenRandom {
    fn new(seed: u64) -> Self {
        Self(XoroshiroRandom::from_seed(seed), None)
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

    /// `MarsagliaPolarGaussian.nextGaussian`: the second value of each pair is cached.
    pub(super) fn next_gaussian(&mut self) -> f64 {
        if let Some(cached) = self.1.take() {
            return cached;
        }
        loop {
            let d = 2.0 * self.next_f64() - 1.0;
            let e = 2.0 * self.next_f64() - 1.0;
            let f = d * d + e * e;
            if f >= 1.0 || f == 0.0 {
                continue;
            }
            let g = (-2.0 * f.ln() / f).sqrt();
            self.1 = Some(e * g);
            return d * g;
        }
    }

    pub(super) fn next_f64(&mut self) -> f64 {
        let upper = i64::from(self.next(26));
        let lower = i64::from(self.next(27));
        // `BitRandomSource.nextDouble` is `long * 1.110223E-16F`: Java promotes both operands to
        // `float`, so the product is rounded to f32 before it is widened back to double.
        (((upper << 27) + lower) as f32 * 1.110_223e-16_f32) as f64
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
/// `pos.relative(Direction.getRandom(random))`: `Direction.values()` is down, up, north, south,
/// west, east.
/// `Direction.values()` order: down, up, north, south, west, east.
const MF_DIRECTIONS: [(&str, [i32; 3]); 6] = [
    ("down", [0, -1, 0]),
    ("up", [0, 1, 0]),
    ("north", [0, 0, -1]),
    ("south", [0, 0, 1]),
    ("west", [-1, 0, 0]),
    ("east", [1, 0, 0]),
];

/// `Util.shuffle`: Fisher-Yates from the back.
fn shuffle_list<T>(list: &mut [T], random: &mut WorldgenRandom) {
    for i in (2..=list.len()).rev() {
        let swap_to = random.next_i32_bound(i as i32) as usize;
        list.swap(i - 1, swap_to);
    }
}

fn random_direction_step(random: &mut WorldgenRandom, pos: [i32; 3]) -> [i32; 3] {
    const STEPS: [[i32; 3]; 6] = [
        [0, -1, 0],
        [0, 1, 0],
        [0, 0, -1],
        [0, 0, 1],
        [-1, 0, 0],
        [1, 0, 0],
    ];
    let step = STEPS[random.next_i32_bound(6) as usize];
    [pos[0] + step[0], pos[1] + step[1], pos[2] + step[2]]
}

/// `Direction.values()` names in order: down, up, north, south, west, east.
const DIRECTION_NAMES: [&str; 6] = ["down", "up", "north", "south", "west", "east"];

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
/// `FancyFoliagePlacer.shouldSkipLocation`: the leaf row is a disc of the given radius measured
/// from the cell centres (`localX`/`localZ` are absolute offsets from the trunk).
fn fancy_foliage_skips(local_x: i32, local_z: i32, radius: i32) -> bool {
    (local_x as f32 + 0.5).powi(2) + (local_z as f32 + 0.5).powi(2) > (radius * radius) as f32
}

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

/// `Util.shuffle`: Fisher-Yates from the end, `nextInt(i)` for `i = size..=2`.
fn shuffle_pick<const N: usize>(random: &mut WorldgenRandom, mut values: [usize; N]) -> [usize; N] {
    for i in (2..=N).rev() {
        let j = random.next_i32_bound(i as i32) as usize;
        values.swap(i - 1, j);
    }
    values
}

/// `Direction.Plane.HORIZONTAL.shuffledCopy`: north, east, south, west.
fn shuffle_horizontal(random: &mut WorldgenRandom) -> [usize; 4] {
    shuffle_pick(random, [0, 1, 2, 3])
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
    /// Extracts the ordered, deduplicated list of biome IDs from a biome-parameters report JSON.
    pub(super) fn extract_biomes(report: &Path) -> Option<Vec<String>> {
        let parameters = read_json(report)?;
        let arr = parameters["biomes"].as_array()?;
        let mut seen = HashSet::with_capacity(64);
        let mut biomes = Vec::with_capacity(64);
        for item in arr {
            let name = item["biome"].as_str()?;
            if seen.insert(name) {
                biomes.push(name.to_owned());
            }
        }
        Some(biomes)
    }

    #[cfg(test)]
    pub(super) fn load(data_root: &Path, report: &Path, step: usize) -> Option<Self> {
        let biomes = Self::extract_biomes(report)?;
        Self::load_biomes(data_root, &biomes, step)
    }

    /// Loads `step` from `data_root` for an explicit ordered list of biome IDs (Overworld, Nether,
    /// or End).
    pub(super) fn load_biomes(data_root: &Path, biomes: &[String], step: usize) -> Option<Self> {
        let (order, membership) = sorted_step(data_root, biomes, step)?;
        let mut climates = HashMap::new();
        for biome in biomes {
            let short = biome.strip_prefix("minecraft:").unwrap_or(biome);
            if let Some(json) = read_json(&data_root.join(format!("worldgen/biome/{short}.json"))) {
                climates.insert(
                    biome.clone(),
                    BiomeClimate {
                        temperature: json["temperature"].as_f64().unwrap_or(0.5) as f32,
                        has_precipitation: json["has_precipitation"].as_bool().unwrap_or(true),
                        frozen_ocean: json["temperature_modifier"].as_str() == Some("frozen"),
                    },
                );
            }
        }
        let climates = Arc::new(climates);
        let mut entries = Vec::new();
        for (index, name) in order.iter().enumerate() {
            let short = name.strip_prefix("minecraft:").unwrap_or(name);
            let Some((modifiers, kind)) = parse_placed(data_root, short) else {
                continue;
            };
            let have = membership.get(name).cloned().unwrap_or_default();
            let have = (have.len() < biomes.len()).then_some(have);
            let local_only = matches!(&*kind, Kind::Spring(_) | Kind::FreezeTopLayer);
            entries.push(Entry {
                index,
                modifiers,
                kind,
                biomes: have,
                local_only,
            });
        }
        (!entries.is_empty()).then_some(Self {
            step,
            entries,
            climates,
        })
    }

    /// `PlacedFeature.place` of a structure's feature element at `pos`, drawing from the caller's
    /// `random` (the structure's per-chunk random, shared by its pieces). `chunk` is the chunk
    /// being written, `origin` the chunk the structure placement runs for; writes outside `chunk`
    /// go to `overlay`.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn place_standalone(
        &self,
        feature: &StandaloneFeature,
        seed: u64,
        chunk: (i32, i32),
        origin: (i32, i32),
        min_y: i32,
        depth: i32,
        blocks: &mut [u16],
        host: &dyn Host,
        frozen: Option<&WorldgenHeights>,
        overlay: &mut FxMap<[i32; 3], u16>,
        random: &mut WorldgenRandom,
        pos: [i32; 3],
    ) {
        let mut scratch = Scratch::default();
        let mut world = World {
            seed,
            chunk,
            origin,
            min_y,
            depth,
            blocks,
            host,
            frozen,
            scratch: &mut scratch,
            climates: &self.climates,
            overlay,
        };
        world.run_modifiers(&feature.modifiers, &feature.kind, None, random, 0, pos);
    }

    /// Places the features of the 3x3 chunks around `chunk` into its `blocks` (`min_y` is the
    /// lowest block, `depth` the world height), using a fresh per-step cross-chunk overlay.
    #[allow(dead_code)]
    pub(super) fn apply(
        &self,
        seed: u64,
        chunk: (i32, i32),
        min_y: i32,
        depth: i32,
        blocks: &mut [u16],
        host: &dyn Host,
    ) -> Vec<([i32; 3], super::decorate::DecoratedBlockEntity)> {
        let mut overlay = FxMap::default();
        self.apply_with_overlay(seed, chunk, min_y, depth, blocks, host, None, &mut overlay)
    }

    /// Like [`Self::apply`], sharing a caller-owned `overlay` of neighbor-chunk writes across
    /// consecutive decoration steps so later steps see earlier steps' neighbor blocks while
    /// remaining 100% independent of chunk generation order.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn apply_with_overlay(
        &self,
        seed: u64,
        chunk: (i32, i32),
        min_y: i32,
        depth: i32,
        blocks: &mut [u16],
        host: &dyn Host,
        frozen: Option<&WorldgenHeights>,
        overlay: &mut FxMap<[i32; 3], u16>,
    ) -> Vec<([i32; 3], super::decorate::DecoratedBlockEntity)> {
        // Pre-collect the union of biomes present in the 3×3 neighborhood so biome-restricted
        // entries that cannot match anywhere nearby are skipped in O(1) without RNG/heightmap work.
        let mut nearby_biomes: Option<HashSet<String>> = None;
        let mut all_known = true;
        for oz in chunk.1 - 1..=chunk.1 + 1 {
            for ox in chunk.0 - 1..=chunk.0 + 1 {
                if let Some(set) = host.chunk_biomes(ox, oz) {
                    nearby_biomes
                        .get_or_insert_with(HashSet::new)
                        .extend(set.iter().cloned());
                } else {
                    all_known = false;
                    break;
                }
            }
            if !all_known {
                nearby_biomes = None;
                break;
            }
        }
        let active_entries: Vec<&Entry> = self
            .entries
            .iter()
            .filter(|entry| match (&entry.biomes, &nearby_biomes) {
                (Some(req), Some(present)) => !req.is_disjoint(present),
                _ => true,
            })
            .collect();
        if active_entries.is_empty() {
            return Vec::new();
        }
        let mut scratch = Scratch {
            tile: Some(Tile::new(chunk, min_y, depth)),
            ..Scratch::default()
        };
        // Earlier steps' cross-chunk writes live in `overlay`; `block_at` reads only the tile, so
        // copy them in once per step.
        if let Some(tile) = scratch.tile.as_ref() {
            for (&pos, &state) in overlay.iter() {
                tile.set(pos[0], pos[1], pos[2], state);
            }
        }
        if self.step == VEGETAL_DECORATION_STEP {
            // Every origin starts from the same pre-step state: copies of the chunk's blocks and
            // one shared overlay. The overlay is not cloned per origin (42k entries) any more —
            // reads go through the dense tile, filled from the overlay once here, and each
            // origin's cross-chunk writes go to `local` so no origin can observe another's work.
            let base_blocks = blocks.to_vec();
            let mut merged_blocks = base_blocks.clone();
            let mut merged_overlay: FxMap<[i32; 3], u16> = FxMap::default();
            scratch.layering = true;
            scratch.local = Some(FxMap::default());
            scratch.track_writes = true;
            for (ox, oz) in replay_order(chunk) {
                scratch.writes.clear();
                if let Some(local) = scratch.local.as_mut() {
                    local.clear();
                }
                for &entry in &active_entries {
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
                        frozen,
                        scratch: &mut scratch,
                        climates: &self.climates,
                        overlay,
                    };
                    world.run(entry, &mut random, 0, [ox * 16, min_y, oz * 16]);
                }
                for &idx in &scratch.writes {
                    merged_blocks[idx] = blocks[idx];
                    blocks[idx] = base_blocks[idx];
                }
                if let Some(tile) = scratch.tile.as_ref() {
                    // Final value of every layered cell, then put the cells back.
                    for &(at, _, pos) in &scratch.undo {
                        merged_overlay.insert(pos, tile.blocks[at].get());
                    }
                    for &(at, previous, _) in scratch.undo.iter().rev() {
                        tile.blocks[at].set(previous);
                    }
                    scratch.undo.clear();
                }
                if let Some(local) = scratch.local.as_mut() {
                    for (pos, state) in local.drain() {
                        merged_overlay.insert(pos, state);
                    }
                }
            }
            scratch.track_writes = false;
            scratch.layering = false;
            scratch.local = None;
            blocks.copy_from_slice(&merged_blocks);
            overlay.extend(merged_overlay);
        } else {
            scratch.track_writes = false;
            for (ox, oz) in replay_order(chunk) {
                for &entry in &active_entries {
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
                        frozen,
                        scratch: &mut scratch,
                        climates: &self.climates,
                        overlay,
                    };
                    world.run(entry, &mut random, 0, [ox * 16, min_y, oz * 16]);
                }
            }
        }
        scratch.block_entities
    }
}

/// The 3×3 chunks whose decorations touch `chunk`, in the order vanilla ran them.
///
/// The decoration tasks of a forceloaded area run column by column — ascending x, and ascending z
/// inside a column (traced on the vanilla 26.3 server: `(0,0) (0,1) (0,2) (1,0) (1,1) …` in two
/// separate runs). A vein of an earlier chunk is therefore overwritten by a later one when both
/// may replace it (`andesite`/`diorite`/`granite` are all in `stone_ore_replaceables`).
fn replay_order(chunk: (i32, i32)) -> impl Iterator<Item = (i32, i32)> {
    (chunk.0 - 1..=chunk.0 + 1)
        .flat_map(move |ox| (chunk.1 - 1..=chunk.1 + 1).map(move |oz| (ox, oz)))
}

/// "Not cached" marker for [`Tile`]; `u16::MAX` is not a block state (see `blocks::state`).
const TILE_EMPTY: u16 = u16::MAX;

thread_local! {
    /// The last tile's cells, so a step refills one buffer instead of allocating megabytes.
    static SPARE_TILE: std::cell::Cell<Vec<std::cell::Cell<u16>>> =
        const { std::cell::Cell::new(Vec::new()) };
}

impl Drop for Tile {
    fn drop(&mut self) {
        SPARE_TILE.set(std::mem::take(&mut self.blocks));
    }
}

/// Dense 3×3-chunk cache of the blocks a feature step reads and writes.
///
/// Features read the neighbours' terrain for every candidate block of every vein, and the
/// cross-chunk writes they make there must be visible to later reads. Keeping that state in the
/// `FxMap` overlay meant one hash probe (plus a rehash every few thousand writes) per block; a
/// dense tile turns those into one array load and keeps the whole working set in one allocation.
/// Cells are filled lazily from the host on the first read, so the tile starts empty and costs
/// nothing for chunks whose features stay inside their own chunk.
struct Tile {
    x0: i32,
    z0: i32,
    min_y: i32,
    depth: i32,
    blocks: Vec<std::cell::Cell<u16>>,
}

impl Tile {
    fn new(chunk: (i32, i32), min_y: i32, depth: i32) -> Self {
        let mut blocks = SPARE_TILE.take();
        blocks.clear();
        blocks.resize(48 * 48 * depth as usize, std::cell::Cell::new(TILE_EMPTY));
        Self {
            x0: (chunk.0 - 1) * 16,
            z0: (chunk.1 - 1) * 16,
            min_y,
            depth,
            blocks,
        }
    }

    #[inline]
    fn index(&self, x: i32, y: i32, z: i32) -> Option<usize> {
        let lx = x - self.x0;
        let lz = z - self.z0;
        let ly = y - self.min_y;
        if (0..48).contains(&lx) && (0..48).contains(&lz) && (0..self.depth).contains(&ly) {
            Some((ly as usize * 48 + lz as usize) * 48 + lx as usize)
        } else {
            None
        }
    }

    #[inline]
    fn set(&self, x: i32, y: i32, z: i32, state: u16) {
        if let Some(index) = self.index(x, y, z) {
            self.blocks[index].set(state);
        }
    }
}

#[derive(Default)]
struct Scratch {
    tested: Vec<u64>,
    /// Reused `[x, y, z, radius]` lane buffer for ore placement.
    ore_data: Vec<f64>,
    /// Blocks written in this chunk by the running replay, so the vegetarian branch can merge
    /// only real changes instead of rescanning every block of every origin.
    writes: Vec<usize>,
    track_writes: bool,
    /// The geode noise (`NormalNoise.createParity(-4, 1.0)` on `LegacyRandomSource(seed)`).
    geode_noise: Option<Arc<ferrite_worldgen::noise::NormalNoise>>,
    /// Block entities emitted by features placed inside this chunk (e.g. dungeon spawners/chests).
    block_entities: Vec<([i32; 3], super::decorate::DecoratedBlockEntity)>,
    /// Dense cache of the 3×3 chunks around the target, shared by every origin replay of the
    /// step (see [`Tile`]).
    tile: Option<Tile>,
    /// While the vegetation step runs, each origin's cross-chunk writes land here instead of the
    /// shared overlay, so one origin cannot see another's placement (the per-origin overlay
    /// clones this replaces). Cleared between origins.
    local: Option<FxMap<[i32; 3], u16>>,
    /// Tile cells written by the running origin while `layering`: `(cell, previous, position)`,
    /// in write order. Undone at the end of the origin so the next one starts from the step's
    /// state without a second dense array or a per-read hash probe.
    undo: Vec<(usize, u16, [i32; 3])>,
    /// `true` while writes go to `local` / the tile's undo layer.
    layering: bool,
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
    /// The chunk's `_WG` heightmaps, frozen before the `FEATURES` status (see
    /// [`WorldgenHeights`]). `None` keeps the old live scan for dimensions that do not pass them.
    frozen: Option<&'a WorldgenHeights>,
    scratch: &'a mut Scratch,
    climates: &'a HashMap<String, BiomeClimate>,
    overlay: &'a mut FxMap<[i32; 3], u16>,
}

fn temperature_noise() -> &'static ferrite_worldgen::noise::SimplexNoise {
    static NOISE: std::sync::OnceLock<ferrite_worldgen::noise::SimplexNoise> =
        std::sync::OnceLock::new();
    NOISE.get_or_init(|| {
        ferrite_worldgen::noise::SimplexNoise::new(
            &mut ferrite_worldgen::random::LegacyRandom::new(1234),
        )
    })
}

fn frozen_temperature_noise() -> &'static [ferrite_worldgen::noise::SimplexNoise; 3] {
    static NOISE: std::sync::OnceLock<[ferrite_worldgen::noise::SimplexNoise; 3]> =
        std::sync::OnceLock::new();
    NOISE.get_or_init(|| {
        let mut rng = ferrite_worldgen::random::LegacyRandom::new(3456);
        [
            ferrite_worldgen::noise::SimplexNoise::new(&mut rng),
            ferrite_worldgen::noise::SimplexNoise::new(&mut rng),
            ferrite_worldgen::noise::SimplexNoise::new(&mut rng),
        ]
    })
}

fn sample_frozen_temperature_noise(x: f64, z: f64) -> f32 {
    let n = frozen_temperature_noise();
    let v0 = n[0].sample_2d(x, z) as f32 * (1.0f32 / 7.0f32);
    let v1 = n[1].sample_2d(x * 0.5, z * 0.5) as f32 * (2.0f32 / 7.0f32);
    let v2 = n[2].sample_2d(x * 0.25, z * 0.25) as f32 * (4.0f32 / 7.0f32);
    v0 + v1 + v2
}

fn is_fluid_state(state: u16) -> bool {
    ferrite_data::blocks::state(state)
        .is_some_and(|(name, _)| matches!(name, "minecraft:water" | "minecraft:lava"))
}

fn biome_temperature(climate: BiomeClimate, x: i32, y: i32, z: i32, sea_level: i32) -> f32 {
    let mut temp = climate.temperature;
    if climate.frozen_ocean {
        let f = f64::from(
            sample_frozen_temperature_noise(f64::from(x) * 0.05, f64::from(z) * 0.05) * 7.0,
        );
        let b = biome_info_noise().sample_2d(f64::from(x) * 0.2, f64::from(z) * 0.2) as f32 as f64;
        if f + b < 0.3 {
            let b2 = biome_info_noise().sample_2d(f64::from(x) * 0.09, f64::from(z) * 0.09) as f32
                as f64;
            if b2 < 0.8 {
                temp = 0.2;
            }
        }
    }
    let threshold = sea_level + 17;
    if y > threshold {
        let n = temperature_noise().sample_2d(f64::from(x as f32 / 8.0), f64::from(z as f32 / 8.0))
            as f32
            * 8.0;
        temp -= (n + y as f32 - threshold as f32) * 0.05 / 40.0;
    }
    temp
}

fn biome_info_noise() -> &'static ferrite_worldgen::noise::SimplexNoise {
    static NOISE: std::sync::OnceLock<ferrite_worldgen::noise::SimplexNoise> =
        std::sync::OnceLock::new();
    NOISE.get_or_init(|| {
        ferrite_worldgen::noise::SimplexNoise::new(
            &mut ferrite_worldgen::random::LegacyRandom::new(2345),
        )
    })
}

impl World<'_> {
    /// The depth-first walk of `FeaturePlacer.place` through the modifiers.
    fn run(&mut self, entry: &Entry, random: &mut WorldgenRandom, at: usize, pos: [i32; 3]) {
        self.run_modifiers(
            &entry.modifiers,
            &entry.kind,
            entry.biomes.as_ref(),
            random,
            at,
            pos,
        );
    }

    fn run_modifiers(
        &mut self,
        modifiers: &[Modifier],
        kind: &Kind,
        biomes: Option<&HashSet<String>>,
        random: &mut WorldgenRandom,
        at: usize,
        pos: [i32; 3],
    ) -> bool {
        let Some(modifier) = modifiers.get(at) else {
            match kind {
                Kind::Ore(ore) => self.place_ore(ore, random, pos),
                Kind::Disk(disk) => self.place_disk(disk, random, pos),
                Kind::Geode(geode) => self.place_geode(geode, random, pos),
                Kind::Spring(spring) => self.place_spring(spring, pos),
                Kind::Lake(lake) => self.place_lake(lake, random, pos),
                Kind::Iceberg(state) => self.place_iceberg(*state, random, pos),
                Kind::SimpleBlock(provider) => {
                    return self.place_simple_block(provider, random, pos);
                }
                Kind::NoOp => return true,
                Kind::HugeMushroom(cfg) => {
                    return self.place_huge_mushroom(cfg, random, pos);
                }
                Kind::CoralTree(sub) => return self.place_coral_tree(sub, random, pos),
                Kind::CoralClaw(sub) => return self.place_coral_claw(sub, random, pos),
                Kind::BlockPile(provider) => self.place_block_pile(provider, random, pos),
                Kind::SimpleRandomSelector(list) => {
                    let pick = random.next_i32_bound(list.len() as i32) as usize;
                    let sub = &list[pick];
                    return self.run_modifiers(&sub.modifiers, &sub.kind, biomes, random, 0, pos);
                }
                Kind::RandomSelector { features, default } => {
                    for (chance, sub) in features {
                        if random.next_f32() < *chance {
                            return self.run_modifiers(
                                &sub.modifiers,
                                &sub.kind,
                                biomes,
                                random,
                                0,
                                pos,
                            );
                        }
                    }
                    return self.run_modifiers(
                        &default.modifiers,
                        &default.kind,
                        biomes,
                        random,
                        0,
                        pos,
                    );
                }
                Kind::WeightedRandomSelector(entries) => {
                    let total: i32 = entries.iter().map(|(w, _)| *w).sum();
                    if total <= 0 {
                        return false;
                    }
                    let mut pick = random.next_i32_bound(total);
                    for (w, sub) in entries {
                        pick -= *w;
                        if pick < 0 {
                            return self.run_modifiers(
                                &sub.modifiers,
                                &sub.kind,
                                biomes,
                                random,
                                0,
                                pos,
                            );
                        }
                    }
                }
                Kind::RandomBooleanSelector { on_true, on_false } => {
                    let sub = if random.next_bool() {
                        on_true
                    } else {
                        on_false
                    };
                    return self.run_modifiers(&sub.modifiers, &sub.kind, biomes, random, 0, pos);
                }
                Kind::VegetationPatch(patch) => {
                    return self.place_vegetation_patch(patch, random, pos);
                }
                Kind::BlockColumn(col) => self.place_block_column(col, random, pos),
                Kind::Tree(tree) => self.place_tree(tree, random, pos),
                Kind::FallenTree(fallen) => self.place_fallen_tree(fallen, random, pos),
                Kind::BlueIce => self.place_blue_ice(random, pos),
                Kind::Spike(spike) => self.place_spike(spike, random, pos),
                Kind::MonsterRoom => self.place_monster_room(random, pos),
                Kind::FreezeTopLayer => self.place_freeze_top_layer(pos),
                Kind::ScatteredOre(ore) => self.place_scattered_ore(ore, random, pos),
                Kind::UnderwaterMagma(cfg) => self.place_underwater_magma(cfg, random, pos),
                Kind::BlockBlob(cfg) => self.place_block_blob(cfg, random, pos),
                Kind::SteppedColumnCluster(cfg) => {
                    self.place_stepped_column_cluster(cfg, random, pos);
                }
                Kind::Bamboo(prob) => self.place_bamboo(*prob, random, pos),
                Kind::Vines => self.place_vines(pos),
                Kind::MultifaceGrowth(cfg) => self.place_multiface_growth(cfg, random, pos),
                Kind::Sequence(subs) | Kind::Overlay(subs) => {
                    let mut placed = false;
                    for sub in subs {
                        placed |=
                            self.run_modifiers(&sub.modifiers, &sub.kind, biomes, random, 0, pos);
                    }
                    return placed;
                }
                Kind::SculkPatch {
                    charge_count,
                    amount_per_charge,
                    spread_attempts,
                    growth_rounds,
                    spread_rounds,
                    catalyst_chance,
                    extra_rare_growths_min,
                    extra_rare_growths_max,
                } => self.place_sculk_patch(
                    *charge_count,
                    *amount_per_charge,
                    *spread_attempts,
                    *growth_rounds,
                    *spread_rounds,
                    *catalyst_chance,
                    (*extra_rare_growths_min, *extra_rare_growths_max),
                    random,
                    pos,
                ),
                Kind::Speleothem(cfg) => self.place_speleothem(cfg, random, pos),
                Kind::SpeleothemCluster(cfg) => self.place_speleothem_cluster(cfg, random, pos),
                Kind::LargeDripstone => self.place_large_dripstone(random, pos),
                Kind::RootSystem(cfg) => self.place_root_system(cfg, biomes, random, pos),
                Kind::ReplaceBlobs(cfg) => self.place_replace_blobs(cfg, random, pos),
                Kind::RandomNeighborSpread(cfg) => {
                    self.place_random_neighbor_spread(cfg, random, pos)
                }
                Kind::DeltaFeature(cfg) => self.place_delta(cfg, random, pos),
                Kind::HugeFungus(cfg) => self.place_huge_fungus(cfg, random, pos),
                Kind::SingleBlockPillar(cfg) => {
                    self.place_single_block_pillar(cfg, biomes, random, pos)
                }
                Kind::ProjectedPatchySquare(cfg) => {
                    self.place_projected_patchy_square(cfg, random, pos)
                }
                Kind::Fossil(cfg) => self.place_fossil(cfg, random, pos),
                Kind::Template(cfg) => self.place_template(cfg, random, pos),
                Kind::EndIsland => self.place_end_island(random, pos),
                Kind::EndSpike => self.place_end_spike(pos),
                Kind::EndGateway => self.place_end_gateway(pos),
                Kind::ChorusPlant => self.place_chorus_plant(random, pos),
                Kind::EndPlatform => self.place_end_platform(pos),
            }
            return true;
        };
        match modifier {
            Modifier::Count(count) => {
                let n = count.sample(random);
                let mut placed = false;
                for _ in 0..n.max(0) {
                    placed |= self.run_modifiers(modifiers, kind, biomes, random, at + 1, pos);
                }
                placed
            }
            Modifier::InSquare => {
                let x = random.next_i32_bound(16) + pos[0];
                let z = random.next_i32_bound(16) + pos[2];
                self.run_modifiers(modifiers, kind, biomes, random, at + 1, [x, pos[1], z])
            }
            Modifier::HeightRange(height) => {
                let y = sample_height(height, random, self.min_y, self.depth);
                self.run_modifiers(modifiers, kind, biomes, random, at + 1, [pos[0], y, pos[2]])
            }
            Modifier::Biome => {
                let keep = match biomes {
                    None => true,
                    Some(set) => set.contains(&self.host.biome(pos[0], pos[1], pos[2])),
                };
                keep && self.run_modifiers(modifiers, kind, biomes, random, at + 1, pos)
            }
            Modifier::Heightmap(hm) => {
                let height = self.heightmap_at(*hm, pos[0], pos[2]);
                height > self.min_y
                    && self.run_modifiers(
                        modifiers,
                        kind,
                        biomes,
                        random,
                        at + 1,
                        [pos[0], height, pos[2]],
                    )
            }
            Modifier::Offset(by) => {
                let dx = by[0].sample(random);
                let dy = by[1].sample(random);
                let dz = by[2].sample(random);
                let moved = [pos[0] + dx, pos[1] + dy, pos[2] + dz];
                self.run_modifiers(modifiers, kind, biomes, random, at + 1, moved)
            }
            Modifier::Filter(filter) => {
                self.test(filter, pos)
                    && self.run_modifiers(modifiers, kind, biomes, random, at + 1, pos)
            }
            Modifier::Rarity(chance) => {
                random.next_f32() < 1.0 / *chance as f32
                    && self.run_modifiers(modifiers, kind, biomes, random, at + 1, pos)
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
                    return false;
                }
                let max_y = self.min_y + self.depth;
                for _ in 0..*max_steps {
                    if self.test(target, cursor) {
                        return self.run_modifiers(modifiers, kind, biomes, random, at + 1, cursor);
                    }
                    cursor[1] += *direction;
                    if cursor[1] < self.min_y || cursor[1] >= max_y {
                        return false;
                    }
                    if let Some(allow) = allowed
                        && !self.test(allow, cursor)
                    {
                        break;
                    }
                }
                self.test(target, cursor)
                    && self.run_modifiers(modifiers, kind, biomes, random, at + 1, cursor)
            }
            Modifier::SurfaceRelativeThreshold {
                heightmap,
                min_inclusive,
                max_inclusive,
            } => {
                let h = i64::from(self.heightmap_at(*heightmap, pos[0], pos[2]));
                let y = i64::from(pos[1]);
                h + i64::from(*min_inclusive) <= y
                    && y <= h + i64::from(*max_inclusive)
                    && self.run_modifiers(modifiers, kind, biomes, random, at + 1, pos)
            }
            Modifier::NoiseThresholdCount {
                noise_level,
                below_noise,
                above_noise,
            } => {
                let v = biome_info_noise()
                    .sample_2d(f64::from(pos[0]) / 200.0, f64::from(pos[2]) / 200.0)
                    as f32 as f64;
                let n = if v < *noise_level {
                    *below_noise
                } else {
                    *above_noise
                };
                let mut placed = false;
                for _ in 0..n.max(0) {
                    placed |= self.run_modifiers(modifiers, kind, biomes, random, at + 1, pos);
                }
                placed
            }
            Modifier::NoiseBasedCount {
                ratio,
                factor,
                offset,
            } => {
                let v = biome_info_noise()
                    .sample_2d(f64::from(pos[0]) / *factor, f64::from(pos[2]) / *factor)
                    as f32 as f64;
                let n = ((v + *offset) * f64::from(*ratio)).ceil() as i32;
                let mut placed = false;
                for _ in 0..n.max(0) {
                    placed |= self.run_modifiers(modifiers, kind, biomes, random, at + 1, pos);
                }
                placed
            }
            Modifier::SurfaceWaterDepth(max_depth) => {
                let floor = self.heightmap_at(HeightmapKind::OceanFloorWg, pos[0], pos[2]);
                let surface = self.heightmap_at(HeightmapKind::WorldSurfaceWg, pos[0], pos[2]);
                surface - floor <= *max_depth
                    && self.run_modifiers(modifiers, kind, biomes, random, at + 1, pos)
            }
            Modifier::CountOnEveryLayer(count) => {
                // `PlacementModifier.getPositions` collects every position of the scan into a
                // stream builder, so all the scan's draws and heightmap reads happen before the
                // first downstream modifier or feature runs.
                let mut found = Vec::new();
                let mut layer = 0;
                loop {
                    let mut found_any = false;
                    let mut i = 0;
                    // `for (i = 0; i < count.sample(random); ++i)` samples the count every pass.
                    while i < count.sample(random) {
                        i += 1;
                        let x = random.next_i32_bound(16) + pos[0];
                        let z = random.next_i32_bound(16) + pos[2];
                        let top = self.heightmap_at(HeightmapKind::MotionBlocking, x, z);
                        if let Some(y) = self.find_on_ground_y(x, top, z, layer) {
                            found_any = true;
                            found.push([x, y, z]);
                        }
                    }
                    layer += 1;
                    if !found_any {
                        break;
                    }
                }
                let mut placed = false;
                for p in found {
                    placed |= self.run_modifiers(modifiers, kind, biomes, random, at + 1, p);
                }
                placed
            }
            Modifier::FixedPlacement(positions) => {
                let mut placed = false;
                for &p in positions {
                    if (p[0].div_euclid(16), p[2].div_euclid(16)) == self.origin {
                        placed |= self.run_modifiers(modifiers, kind, biomes, random, at + 1, p);
                    }
                }
                placed
            }
            Modifier::RandomlySelected(list) => {
                let mut placed = false;
                if !list.is_empty() {
                    let pick = random.next_i32_bound(list.len() as i32) as usize;
                    let chosen = &list[pick];
                    // Run chosen modifier followed by remaining modifiers
                    match chosen {
                        Modifier::Offset([ox, oy, oz]) => {
                            let dx = ox.sample(random);
                            let dy = oy.sample(random);
                            let dz = oz.sample(random);
                            let next = [pos[0] + dx, pos[1] + dy, pos[2] + dz];
                            placed |=
                                self.run_modifiers(modifiers, kind, biomes, random, at + 1, next);
                        }
                        _ => {
                            placed |=
                                self.run_modifiers(modifiers, kind, biomes, random, at + 1, pos);
                        }
                    }
                }
                placed
            }
            Modifier::Cuboid {
                xz_size,
                y_size,
                include_edges,
                include_interior,
            } => {
                // `CuboidPlacement.modify` samples y, then the two horizontal sizes.
                let ys = y_size.sample(random);
                let xs = xz_size.sample(random);
                let zs = xz_size.sample(random);
                let mut placed = false;
                for dx in 0..=xs {
                    for dy in 0..=ys {
                        for dz in 0..=zs {
                            let xe = dx == 0 || dx == xs;
                            let ye = dy == 0 || dy == ys;
                            let ze = dz == 0 || dz == zs;
                            let edge = (xe && ye) || (ye && ze) || (xe && ze);
                            if !include_edges && edge {
                                continue;
                            }
                            if !include_interior && !xe && !ye && !ze {
                                continue;
                            }
                            placed |= self.run_modifiers(
                                modifiers,
                                kind,
                                biomes,
                                random,
                                at + 1,
                                [pos[0] + dx, pos[1] + dy, pos[2] + dz],
                            );
                        }
                    }
                }
                placed
            }
            Modifier::RandomChance(chance) => {
                random.next_f32() < *chance
                    && self.run_modifiers(modifiers, kind, biomes, random, at + 1, pos)
            }
        }
    }

    /// `CountOnEveryLayerPlacement.findOnGroundYPosition`.
    fn find_on_ground_y(&self, x: i32, start_y: i32, z: i32, target_layer: i32) -> Option<i32> {
        let bedrock = ferrite_data::blocks::default_state("minecraft:bedrock").unwrap_or(0);
        let is_empty = |s: u16| ferrite_data::block_props::get(s).is_air || is_fluid_state(s);
        let mut layer = 0;
        let mut above = self.block_at(x, start_y, z).unwrap_or(0);
        for y in (self.min_y + 1..=start_y).rev() {
            let below = self.block_at(x, y - 1, z).unwrap_or(0);
            if !is_empty(below) && is_empty(above) && below != bedrock {
                if layer == target_layer {
                    return Some(y);
                }
                layer += 1;
            }
            above = below;
        }
        None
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
            Rule::Block(target) => {
                ferrite_data::blocks::state(state).is_some_and(|(name, _)| name == target)
            }
            Rule::Height(min, max) => (*min..=*max).contains(&y),
        }
    }

    /// The block at a position: the chunk being written, else this origin's layered writes, else
    /// the dense tile, else the cross-step neighbour overlay, else its neighbours' raw terrain.
    fn block_at(&self, x: i32, y: i32, z: i32) -> Option<u16> {
        if let Some(i) = self.index(x, y, z) {
            return Some(self.blocks[i]);
        }
        if let Some(tile) = self.scratch.tile.as_ref()
            && let Some(at) = tile.index(x, y, z)
        {
            // The tile already holds the overlay (copied in at the start of the step), every
            // write since, and this origin's layered writes, so an empty cell can only be raw
            // neighbour terrain: no hash probe on this path.
            let value = tile.blocks[at].get();
            if value != TILE_EMPTY {
                return Some(value);
            }
            let state = self.host.block(x, y, z);
            if let Some(state) = state {
                tile.blocks[at].set(state);
            }
            return state;
        }
        if let Some(local) = &self.scratch.local
            && let Some(state) = local.get(&[x, y, z])
        {
            return Some(*state);
        }
        if let Some(state) = self.overlay.get(&[x, y, z]).copied() {
            return Some(state);
        }
        self.host.block(x, y, z)
    }

    /// Writes a block into this chunk if inside bounds, or records it into the cross-step
    /// neighbor overlay so subsequent steps in the 3×3 neighborhood observe it.
    fn set_world_block(&mut self, x: i32, y: i32, z: i32, state: u16) {
        if let Some(at) = self.index(x, y, z) {
            if self.blocks[at] != state {
                self.blocks[at] = state;
                if self.scratch.track_writes {
                    self.scratch.writes.push(at);
                }
            }
        } else if y >= self.min_y && y < self.min_y + self.depth {
            if self.scratch.layering {
                let scratch = &mut *self.scratch;
                match scratch
                    .tile
                    .as_ref()
                    .and_then(|t| t.index(x, y, z).map(|i| (t, i)))
                {
                    Some((tile, at)) => {
                        // Layer the write in the tile itself; `undo` restores the cell when the
                        // origin ends (see `apply_with_overlay`).
                        scratch.undo.push((at, tile.blocks[at].get(), [x, y, z]));
                        tile.blocks[at].set(state);
                    }
                    None => {
                        scratch
                            .local
                            .get_or_insert_with(FxMap::default)
                            .insert([x, y, z], state);
                    }
                }
            } else {
                self.overlay.insert([x, y, z], state);
                if let Some(tile) = self.scratch.tile.as_ref() {
                    tile.set(x, y, z, state);
                }
            }
        }
    }

    fn name_at(&self, x: i32, y: i32, z: i32) -> Option<&'static str> {
        self.block_at(x, y, z)
            .and_then(ferrite_data::blocks::state)
            .map(|(name, _)| name)
    }

    fn is_air(&self, x: i32, y: i32, z: i32) -> bool {
        self.block_at(x, y, z)
            .is_some_and(|state| ferrite_data::block_props::get(state).is_air)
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

    /// The `blocks_motion_in_heightmap` tag as a per-state flag: vanilla's `OCEAN_FLOOR_WG`
    /// predicate.
    fn ocean_floor_blocks() -> &'static Vec<bool> {
        static BLOCKING: std::sync::OnceLock<Vec<bool>> = std::sync::OnceLock::new();
        BLOCKING.get_or_init(|| {
            let members = crate::game::block_tags::members("minecraft:blocks_motion_in_heightmap");
            (0..ferrite_data::blocks::STATE_COUNT)
                .map(|id| {
                    members.as_ref().is_some_and(|set| {
                        ferrite_data::blocks::state(id as u16).is_some_and(|(n, _)| set.contains(n))
                    })
                })
                .collect()
        })
    }

    fn heightmap_at(&self, kind: HeightmapKind, x: i32, z: i32) -> i32 {
        let (lx, lz) = (x - self.chunk.0 * 16, z - self.chunk.1 * 16);
        match kind {
            HeightmapKind::OceanFloorWg => {
                if let Some(heights) = self.frozen
                    && (0..16).contains(&lx)
                    && (0..16).contains(&lz)
                {
                    return heights.ocean_floor[lz as usize * 16 + lx as usize];
                }
                if (0..16).contains(&lx) && (0..16).contains(&lz) {
                    let blocking = Self::ocean_floor_blocks();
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
                if let Some(heights) = self.frozen
                    && (0..16).contains(&lx)
                    && (0..16).contains(&lz)
                {
                    return heights.world_surface[lz as usize * 16 + lx as usize];
                }
                if (0..16).contains(&lx) && (0..16).contains(&lz) {
                    let layers = self.blocks.len() / 256;
                    let col = lz as usize * 16 + lx as usize;
                    for y in (0..layers).rev() {
                        if !ferrite_data::block_props::get(self.blocks[y * 256 + col]).is_air {
                            return self.min_y + y as i32 + 1;
                        }
                    }
                    return self.min_y;
                }
                // A neighbour's frozen heightmap is its bare terrain: feature writes this pass
                // has put into the overlay never update a `_WG` heightmap.
                let top = self
                    .host
                    .block_top_y(x, z)
                    .unwrap_or(self.min_y + self.depth - 1);
                for y in (self.min_y..=top).rev() {
                    if self
                        .host
                        .block(x, y, z)
                        .is_some_and(|s| !ferrite_data::block_props::get(s).is_air)
                    {
                        return y + 1;
                    }
                }
                self.min_y
            }
            // The non-`_WG` heightmaps are tracked by `ProtoChunk.setBlockState` through the
            // whole `FEATURES` status, so they do see structure and feature blocks.
            HeightmapKind::OceanFloor | HeightmapKind::WorldSurface => {
                let blocking = Self::ocean_floor_blocks();
                let matches = |state: u16| match kind {
                    HeightmapKind::OceanFloor => {
                        blocking.get(usize::from(state)).copied().unwrap_or(false)
                    }
                    _ => !ferrite_data::block_props::get(state).is_air,
                };
                if (0..16).contains(&lx) && (0..16).contains(&lz) {
                    let layers = self.blocks.len() / 256;
                    let col = lz as usize * 16 + lx as usize;
                    for y in (0..layers).rev() {
                        if matches(self.blocks[y * 256 + col]) {
                            return self.min_y + y as i32 + 1;
                        }
                    }
                    return self.min_y;
                }
                for y in (self.min_y..self.min_y + self.depth).rev() {
                    if self.block_at(x, y, z).is_some_and(matches) {
                        return y + 1;
                    }
                }
                self.min_y
            }
            HeightmapKind::MotionBlocking | HeightmapKind::MotionBlockingNoLeaves => {
                let bit = match kind {
                    HeightmapKind::MotionBlocking => ferrite_data::block_props::MOTION_BLOCKING,
                    HeightmapKind::MotionBlockingNoLeaves => {
                        ferrite_data::block_props::MOTION_BLOCKING_NO_LEAVES
                    }
                    _ => unreachable!(),
                };
                let (lx, lz) = (x - self.chunk.0 * 16, z - self.chunk.1 * 16);
                if (0..16).contains(&lx) && (0..16).contains(&lz) {
                    let layers = self.blocks.len() / 256;
                    let col = lz as usize * 16 + lx as usize;
                    for y in (0..layers).rev() {
                        if ferrite_data::block_props::get(self.blocks[y * 256 + col]).heightmaps
                            & bit
                            != 0
                        {
                            return self.min_y + y as i32 + 1;
                        }
                    }
                    return self.min_y;
                }
                let mut top = self.min_y + self.depth - 1;
                if self.overlay.is_empty()
                    && let Some(cap) = self.host.block_top_y(x, z)
                {
                    top = top.min(cap);
                }
                for y in (self.min_y..=top).rev() {
                    if self
                        .block_at(x, y, z)
                        .is_some_and(|s| ferrite_data::block_props::get(s).heightmaps & bit != 0)
                    {
                        return y + 1;
                    }
                }
                self.min_y
            }
        }
    }

    fn tag_has(tag: &'static str, state: u16) -> bool {
        let Some((name, _)) = ferrite_data::blocks::state(state) else {
            return false;
        };
        crate::game::block_tags::members(tag).is_some_and(|set| set.contains(name))
    }

    /// Vanilla `BlockState.canSurvive` for the vegetation blocks placed in `vegetal_decoration`.
    fn can_survive(&self, state: u16, pos: [i32; 3]) -> bool {
        let Some((name, _)) = ferrite_data::blocks::state(state) else {
            return false;
        };
        // `BlockState.canSurvive` is true by default: only plant-like blocks (no full collision
        // box) have a support rule, so a full block such as `potent_sulfur` always survives.
        if ferrite_data::block_props::get(state).full_collision {
            return true;
        }
        let below = self.block_at(pos[0], pos[1] - 1, pos[2]);
        let above = self.block_at(pos[0], pos[1] + 1, pos[2]);
        let below_name = below.and_then(ferrite_data::blocks::state).map(|(n, _)| n);
        match name {
            "minecraft:lily_pad" => {
                let cur_not_fluid = self
                    .block_at(pos[0], pos[1], pos[2])
                    .is_some_and(|s| ferrite_data::block_props::get(s).fluid.is_none());
                cur_not_fluid
                    && below.is_some_and(|s| Self::tag_has("minecraft:supports_lily_pad", s))
            }
            "minecraft:brown_mushroom" | "minecraft:red_mushroom" => {
                below.is_some_and(|s| ferrite_data::block_props::get(s).is_solid_render)
            }
            "minecraft:spore_blossom" => {
                above.is_some_and(|s| ferrite_data::block_props::get(s).full_collision)
            }
            "minecraft:moss_carpet" | "minecraft:pale_moss_carpet" => {
                below.is_some_and(|s| !ferrite_data::block_props::get(s).is_air)
            }
            "minecraft:leaf_litter" => {
                below.is_some_and(|s| ferrite_data::block_props::get(s).full_collision)
            }
            "minecraft:dead_bush" | "minecraft:short_dry_grass" | "minecraft:tall_dry_grass" => {
                below.is_some_and(|s| Self::tag_has("minecraft:supports_dry_vegetation", s))
            }
            // `NetherRootsBlock`, `NetherSproutsBlock` and `NetherFungusBlock`: the block below
            // must carry the block's own support tag.
            "minecraft:crimson_roots" => {
                below.is_some_and(|s| Self::tag_has("minecraft:supports_crimson_roots", s))
            }
            "minecraft:warped_roots" => {
                below.is_some_and(|s| Self::tag_has("minecraft:supports_warped_roots", s))
            }
            "minecraft:nether_sprouts" => {
                below.is_some_and(|s| Self::tag_has("minecraft:supports_nether_sprouts", s))
            }
            "minecraft:crimson_fungus" => {
                below.is_some_and(|s| Self::tag_has("minecraft:supports_crimson_fungus", s))
            }
            "minecraft:warped_fungus" => {
                below.is_some_and(|s| Self::tag_has("minecraft:supports_warped_fungus", s))
            }
            // `SoulFireBlock.canSurviveOnBlock`.
            "minecraft:soul_fire" => {
                below.is_some_and(|s| Self::tag_has("minecraft:soul_fire_base_blocks", s))
            }
            // `FireBlock.canSurvive`: a sturdy top face below, or any flammable neighbour (the
            // Nether's blocks do not burn, so only the sturdy face is ported).
            "minecraft:fire" => {
                below.is_some_and(|s| ferrite_data::block_props::get(s).full_collision)
            }
            "minecraft:azalea" | "minecraft:flowering_azalea" => {
                below.is_some_and(|s| Self::tag_has("minecraft:supports_azalea", s))
            }
            "minecraft:cactus" => {
                let base_ok = below.is_some_and(|s| Self::tag_has("minecraft:supports_cactus", s));
                let sides_ok = [(-1, 0), (1, 0), (0, -1), (0, 1)].iter().all(|&(dx, dz)| {
                    self.block_at(pos[0] + dx, pos[1], pos[2] + dz)
                        .is_none_or(|s| {
                            !ferrite_data::block_props::get(s).blocks_motion
                                && ferrite_data::blocks::state(s)
                                    .is_none_or(|(n, _)| n != "minecraft:lava")
                        })
                });
                base_ok && sides_ok
            }
            "minecraft:cactus_flower" => below.is_some_and(|s| {
                below_name == Some("minecraft:cactus")
                    || ferrite_data::block_props::get(s).full_collision
            }),
            "minecraft:sugar_cane" => {
                if below_name == Some("minecraft:sugar_cane") {
                    return true;
                }
                let soil = below.is_some_and(|s| Self::tag_has("minecraft:supports_sugar_cane", s));
                soil && [(-1, 0), (1, 0), (0, -1), (0, 1)].iter().any(|&(dx, dz)| {
                    self.block_at(pos[0] + dx, pos[1] - 1, pos[2] + dz)
                        .is_some_and(|s| {
                            Self::tag_has("minecraft:supports_sugar_cane_adjacently", s)
                        })
                })
            }
            "minecraft:pumpkin" | "minecraft:melon" => true,
            // `SeagrassBlock`/`TallSeagrassBlock.mayPlaceOn`: a sturdy top face that is not
            // `CANNOT_SUPPORT_SEAGRASS`; the tall lower half also needs full water.
            "minecraft:seagrass" | "minecraft:tall_seagrass" => {
                let sturdy = below.is_some_and(|s| {
                    ferrite_data::block_props::get(s).full_collision
                        && !Self::tag_has("minecraft:cannot_support_seagrass", s)
                });
                if name == "minecraft:tall_seagrass" {
                    sturdy
                        && self
                            .block_at(pos[0], pos[1], pos[2])
                            .is_some_and(is_full_water)
                } else {
                    sturdy
                }
            }
            // `SeaPickleBlock.mayPlaceOn`: a collision face (full blocks qualify).
            "minecraft:sea_pickle" => {
                below.is_some_and(|s| ferrite_data::block_props::get(s).full_collision)
            }
            // `BaseCoralWallFanBlock.canSurvive`: the block behind the facing direction is
            // sturdy (`pos.relative(facing.getOpposite())`).
            _ if Self::tag_has("minecraft:wall_corals", state) => {
                let facing = ferrite_data::blocks::state(state).and_then(|(_, props)| {
                    props
                        .iter()
                        .find(|(key, _)| *key == "facing")
                        .map(|(_, value)| *value)
                });
                let (dx, dz) = match facing {
                    Some("north") => (0, 1),
                    Some("south") => (0, -1),
                    Some("west") => (1, 0),
                    Some("east") => (-1, 0),
                    _ => (0, 0),
                };
                self.block_at(pos[0] + dx, pos[1], pos[2] + dz)
                    .is_some_and(|s| ferrite_data::block_props::get(s).full_collision)
            }
            // `BaseCoralPlantTypeBlock.canSurvive`: a sturdy top face below (plants and fans).
            _ if Self::tag_has("minecraft:coral_plants", state) => {
                below.is_some_and(|s| ferrite_data::block_props::get(s).full_collision)
            }
            _ => below.is_some_and(|s| Self::tag_has("minecraft:supports_vegetation", s)),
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
            Predicate::WouldSurvive(state, by) => {
                self.can_survive(*state, [pos[0] + by[0], pos[1] + by[1], pos[2] + by[2]])
            }
            Predicate::HasSturdyFace(by) => self
                .block_at(pos[0] + by[0], pos[1] + by[1], pos[2] + by[2])
                .is_some_and(|s| ferrite_data::block_props::get(s).full_collision),
            Predicate::Replaceable(by) => self
                .block_at(pos[0] + by[0], pos[1] + by[1], pos[2] + by[2])
                .is_some_and(|s| ferrite_data::block_props::get(s).replaceable),
            Predicate::HeightRange(min, max) => {
                let (lo, hi) = (
                    min.resolve(self.min_y, self.depth),
                    max.resolve(self.min_y, self.depth),
                );
                pos[1] >= lo && pos[1] <= hi
            }
            Predicate::Not(inner) => !self.test(inner, pos),
            Predicate::AnyOf(list) => list.iter().any(|p| self.test(p, pos)),
            Predicate::AllOf(list) => list.iter().all(|p| self.test(p, pos)),
            Predicate::VolumeMatch(inner, min, max) => (min[0]..=max[0]).all(|x| {
                (min[1]..=max[1]).all(|y| {
                    (min[2]..=max[2])
                        .all(|z| self.test(inner, [pos[0] + x, pos[1] + y, pos[2] + z]))
                })
            }),
        }
    }

    fn sample_provider_opt(
        &self,
        provider: &StateProvider,
        random: &mut WorldgenRandom,
        pos: [i32; 3],
    ) -> Option<u16> {
        match provider {
            StateProvider::Rules(rules, fallback) => rules
                .iter()
                .find(|(p, _)| self.test(p, pos))
                .map(|(_, state)| *state)
                .or(*fallback),
            other => Some(self.sample_provider(other, random, pos)),
        }
    }

    fn sample_provider(
        &self,
        provider: &StateProvider,
        random: &mut WorldgenRandom,
        pos: [i32; 3],
    ) -> u16 {
        let pick_by_noise = |states: &[u16], value: f32| -> u16 {
            let clamped = ((1.0 + value) / 2.0).clamp(0.0, 0.9999);
            states[(clamped * states.len() as f32) as usize]
        };
        match provider {
            StateProvider::Simple(state) => *state,
            StateProvider::RandomBlock(states) => {
                if states.is_empty() {
                    0
                } else {
                    states[random.next_i32_bound(states.len() as i32) as usize]
                }
            }
            StateProvider::Rules(rules, fallback) => rules
                .iter()
                .find(|(p, _)| self.test(p, pos))
                .map_or(fallback.unwrap_or(0), |(_, state)| *state),
            StateProvider::Weighted(entries) => {
                let total: i32 = entries.iter().map(|(w, _)| *w).sum();
                if total <= 0 {
                    return entries[0].1;
                }
                let mut pick = random.next_i32_bound(total);
                for (w, state) in entries {
                    pick -= *w;
                    if pick < 0 {
                        return *state;
                    }
                }
                entries.last().map_or(0, |(_, s)| *s)
            }
            StateProvider::Noise {
                noise,
                scale,
                states,
            } => {
                let s = f64::from(*scale);
                let v = noise.get_value(
                    f64::from(pos[0]) * s,
                    f64::from(pos[1]) * s,
                    f64::from(pos[2]) * s,
                ) as f32;
                pick_by_noise(states, v)
            }
            StateProvider::NoiseThreshold {
                noise,
                scale,
                threshold,
                high_chance,
                default_state,
                low_states,
                high_states,
            } => {
                let s = f64::from(*scale);
                let v = noise.get_value(
                    f64::from(pos[0]) * s,
                    f64::from(pos[1]) * s,
                    f64::from(pos[2]) * s,
                ) as f32;
                if f64::from(v) < f64::from(*threshold) {
                    low_states[random.next_i32_bound(low_states.len() as i32) as usize]
                } else if random.next_f32() < *high_chance {
                    high_states[random.next_i32_bound(high_states.len() as i32) as usize]
                } else {
                    *default_state
                }
            }
            StateProvider::DualNoise {
                noise,
                scale,
                slow_noise,
                slow_scale,
                variety,
                states,
            } => {
                let slow = slow_noise.get_value(
                    f64::from(pos[0] as f32 * *slow_scale),
                    f64::from(pos[1] as f32 * *slow_scale),
                    f64::from(pos[2] as f32 * *slow_scale),
                ) as f32 as f64;
                let t = ((slow + 1.0) / 2.0).clamp(0.0, 1.0);
                let count =
                    (f64::from(variety.0) + t * f64::from(variety.1 + 1 - variety.0)) as usize;
                let mut pool = Vec::with_capacity(count.max(1));
                for i in 0..count {
                    let v = noise.get_value(
                        f64::from(pos[0] + i as i32 * 54545) * f64::from(*scale),
                        f64::from(pos[1]) * f64::from(*scale),
                        f64::from(pos[2] + i as i32 * 34234) * f64::from(*scale),
                    ) as f32;
                    pool.push(pick_by_noise(states, v));
                }
                if pool.is_empty() {
                    return states[0];
                }
                let s = f64::from(*scale);
                let v = noise.get_value(
                    f64::from(pos[0]) * s,
                    f64::from(pos[1]) * s,
                    f64::from(pos[2]) * s,
                ) as f32;
                pick_by_noise(&pool, v)
            }
            StateProvider::Rotated { source, direction } => {
                let base = self.sample_provider(source, random, pos);
                let direction = direction.unwrap_or_else(|| {
                    random.next_i32_bound(DIRECTION_NAMES.len() as i32) as usize
                });
                let name = DIRECTION_NAMES[direction];
                let axis = match direction {
                    0 | 1 => "y",
                    2 | 3 => "z",
                    _ => "x",
                };
                let state = set_property(base, "axis", axis);
                let state = set_property(state, "facing", name);
                if direction >= 2 {
                    set_property(state, "horizontal_facing", name)
                } else {
                    state
                }
            }
            StateProvider::RandomizedInt {
                source,
                property,
                values,
            } => {
                let base = self.sample_provider(source, random, pos);
                let n = values.sample(random);
                set_property(base, property, &n.to_string())
            }
        }
    }

    /// `BlockPileFeature.place`: a flattened blob of `provider`'s block over a 5x5 to 7x7 square,
    /// one block thick on the ground and one above, each cell placed only on air above a sturdy
    /// top face (`dirt_path` is a coin flip).
    fn place_block_pile(
        &mut self,
        provider: &StateProvider,
        random: &mut WorldgenRandom,
        origin: [i32; 3],
    ) {
        if origin[1] < self.min_y + 5 {
            return;
        }
        let x_radius = 2 + random.next_i32_bound(2);
        let z_radius = 2 + random.next_i32_bound(2);
        // `BlockPos.betweenClosed` iterates x fastest, then y, then z.
        for z in origin[2] - z_radius..=origin[2] + z_radius {
            for y in origin[1]..=origin[1] + 1 {
                for x in origin[0] - x_radius..=origin[0] + x_radius {
                    let (dx, dz) = (origin[0] - x, origin[2] - z);
                    let roll = random.next_f32() * 10.0 - random.next_f32() * 6.0;
                    if (dx * dx + dz * dz) as f32 <= roll || f64::from(random.next_f32()) < 0.031 {
                        self.try_place_pile_block(provider, random, [x, y, z]);
                    }
                }
            }
        }
    }

    fn try_place_pile_block(
        &mut self,
        provider: &StateProvider,
        random: &mut WorldgenRandom,
        pos: [i32; 3],
    ) {
        if !self.is_air(pos[0], pos[1], pos[2]) {
            return;
        }
        let below = self.block_at(pos[0], pos[1] - 1, pos[2]);
        let on_path = below.is_some_and(|s| {
            ferrite_data::blocks::state(s).is_some_and(|(name, _)| name == "minecraft:dirt_path")
        });
        let may_place = if on_path {
            random.next_bool()
        } else {
            below.is_some_and(|s| ferrite_data::block_props::get(s).full_collision)
        };
        if may_place {
            let state = self.sample_provider(provider, random, pos);
            self.set_world_block(pos[0], pos[1], pos[2], state);
        }
    }

    /// `SimpleBlockFeature.place`, including `DoublePlantBlock` upper-half placement.
    fn place_simple_block(
        &mut self,
        provider: &StateProvider,
        random: &mut WorldgenRandom,
        pos: [i32; 3],
    ) -> bool {
        let state = self.sample_provider(provider, random, pos);
        if !self.can_survive(state, pos) {
            return false;
        }
        let is_double = ferrite_data::blocks::state(state).is_some_and(|(name, props)| {
            props.iter().any(|(k, _)| *k == "half")
                && matches!(
                    name,
                    "minecraft:tall_grass"
                        | "minecraft:large_fern"
                        | "minecraft:sunflower"
                        | "minecraft:lilac"
                        | "minecraft:rose_bush"
                        | "minecraft:peony"
                        | "minecraft:pitcher_plant"
                        | "minecraft:tall_seagrass"
                )
        });
        if is_double {
            let Some(above) = self.block_at(pos[0], pos[1] + 1, pos[2]) else {
                return false;
            };
            let above_props = ferrite_data::block_props::get(above);
            let same_fluid = ferrite_data::block_props::get(state).fluid == above_props.fluid;
            if !above_props.is_air && !(same_fluid && above_props.replaceable) {
                return false;
            }
            let lower = set_property(state, "half", "lower");
            let upper = set_property(state, "half", "upper");
            self.set_world_block(pos[0], pos[1], pos[2], lower);
            self.set_world_block(pos[0], pos[1] + 1, pos[2], upper);
        } else {
            self.set_world_block(pos[0], pos[1], pos[2], state);
        }
        true
    }

    /// `VegetationPatchFeature.place`.
    fn place_vegetation_patch(
        &mut self,
        patch: &VegetationPatch,
        random: &mut WorldgenRandom,
        origin: [i32; 3],
    ) -> bool {
        let rx = patch.xz_radius.sample(random) + 1;
        let rz = patch.xz_radius.sample(random) + 1;
        let dir = patch.surface_dir;
        let opp = -dir;
        let mut ground_positions: Vec<[i32; 3]> = Vec::new();
        for dx in -rx..=rx {
            let x_edge = dx == -rx || dx == rx;
            for dz in -rz..=rz {
                let z_edge = dz == -rz || dz == rz;
                let is_edge = x_edge || z_edge;
                let is_corner = x_edge && z_edge;
                let edge_not_corner = is_edge && !is_corner;
                if is_corner {
                    continue;
                }
                if edge_not_corner
                    && (patch.extra_edge_column_chance == 0.0
                        || random.next_f32() > patch.extra_edge_column_chance)
                {
                    continue;
                }
                let mut cur = [origin[0] + dx, origin[1], origin[2] + dz];
                let mut steps = 0;
                while steps < patch.vertical_range && self.is_air(cur[0], cur[1], cur[2]) {
                    cur[1] += dir;
                    steps += 1;
                }
                steps = 0;
                while steps < patch.vertical_range && !self.is_air(cur[0], cur[1], cur[2]) {
                    cur[1] += opp;
                    steps += 1;
                }
                let below = [cur[0], cur[1] + dir, cur[2]];
                if !self.is_air(cur[0], cur[1], cur[2]) {
                    continue;
                }
                let sturdy = self
                    .block_at(below[0], below[1], below[2])
                    .is_some_and(|s| ferrite_data::block_props::get(s).full_collision);
                if !sturdy {
                    continue;
                }
                // `placeGroundPatch` samples the depth first, then rolls the extra block.
                let depth = patch.depth.sample(random)
                    + if patch.extra_bottom_block_chance > 0.0
                        && random.next_f32() < patch.extra_bottom_block_chance
                    {
                        1
                    } else {
                        0
                    };
                let mut gpos = below;
                let mut placed_any = false;
                for i in 0..depth {
                    let gstate = self.sample_provider(&patch.ground_state, random, gpos);
                    let Some(existing) = self.block_at(gpos[0], gpos[1], gpos[2]) else {
                        break;
                    };
                    let same_block = ferrite_data::blocks::state(gstate).map(|(n, _)| n)
                        == ferrite_data::blocks::state(existing).map(|(n, _)| n);
                    if same_block {
                        if i == 0 {
                            placed_any = true;
                        }
                        continue;
                    }
                    if !patch
                        .replaceable
                        .get(usize::from(existing))
                        .copied()
                        .unwrap_or(false)
                    {
                        placed_any = i != 0;
                        break;
                    }
                    self.set_world_block(gpos[0], gpos[1], gpos[2], gstate);
                    gpos[1] += dir;
                    placed_any = true;
                }
                if placed_any {
                    ground_positions.push(below);
                }
            }
        }
        // `WaterloggedVegetationPatchFeature.placeGroundPatch`: ground cells with no open face
        // become water, and only those cells grow vegetation (the returned set).
        let vegetation_positions = if patch.waterlogged {
            let mut enclosed = Vec::new();
            for pos in ground_positions {
                let exposed = [(-1, 0, 0), (1, 0, 0), (0, 0, -1), (0, 0, 1), (0, -1, 0)]
                    .iter()
                    .any(|&(dx, dy, dz)| {
                        self.block_at(pos[0] + dx, pos[1] + dy, pos[2] + dz)
                            .is_none_or(|s| !ferrite_data::block_props::get(s).full_collision)
                    });
                if !exposed {
                    enclosed.push(pos);
                }
            }
            let water = ferrite_data::blocks::default_state("minecraft:water").unwrap_or(0);
            for &pos in &enclosed {
                self.set_world_block(pos[0], pos[1], pos[2], water);
            }
            enclosed
        } else {
            ground_positions
        };
        for pos in &vegetation_positions {
            if patch.vegetation_chance > 0.0 && random.next_f32() < patch.vegetation_chance {
                // The waterlogged override runs the plant one cell below the usual spot and then
                // waterlogs the cell above the new plant when it supports the property.
                let veg_pos = if patch.waterlogged {
                    *pos
                } else {
                    [pos[0], pos[1] + opp, pos[2]]
                };
                let placed = self.run_modifiers(
                    &patch.vegetation_feature.modifiers,
                    &patch.vegetation_feature.kind,
                    None,
                    random,
                    0,
                    veg_pos,
                );
                if patch.waterlogged && placed {
                    let above = [pos[0], pos[1] + 1, pos[2]];
                    if let Some(state) = self.block_at(above[0], above[1], above[2])
                        && ferrite_data::blocks::state(state).is_some_and(|(_, props)| {
                            props
                                .iter()
                                .any(|(key, value)| *key == "waterlogged" && *value == "false")
                        })
                    {
                        let wet = set_property(state, "waterlogged", "true");
                        self.set_world_block(above[0], above[1], above[2], wet);
                    }
                }
            }
        }
        !vegetation_positions.is_empty()
    }

    /// `AbstractHugeMushroomFeature.place`: the cap is written before the trunk, and a block is
    /// only replaced when it is air or in `REPLACEABLE_BY_MUSHROOMS`.
    fn place_huge_mushroom(
        &mut self,
        cfg: &HugeMushroom,
        random: &mut WorldgenRandom,
        origin: [i32; 3],
    ) -> bool {
        // `getTreeHeight`: `3 + nextInt(3)` above the minimum of 4, doubled on `nextInt(12) == 0`.
        let mut height = random.next_i32_bound(3) + 4;
        if random.next_i32_bound(12) == 0 {
            height *= 2;
        }
        if origin[1] < self.min_y + 1 || origin[1] + height + 1 > self.min_y + self.depth - 1 {
            return false;
        }
        if !self.test(&cfg.can_place_on, [origin[0], origin[1] - 1, origin[2]]) {
            return false;
        }
        // `isValidPosition`: every cell of the cap's footprint is air or leaves.
        for dy in 0..=height {
            let radius = if cfg.red {
                if dy >= height - 3 {
                    cfg.foliage_radius
                } else {
                    0
                }
            } else if dy > 3 {
                cfg.foliage_radius
            } else {
                0
            };
            for dx in -radius..=radius {
                for dz in -radius..=radius {
                    let ok = self
                        .block_at(origin[0] + dx, origin[1] + dy, origin[2] + dz)
                        .is_some_and(|state| {
                            ferrite_data::block_props::get(state).is_air
                                || Self::tag_has("minecraft:leaves", state)
                        });
                    if !ok {
                        return false;
                    }
                }
            }
        }
        if cfg.red {
            self.huge_red_cap(cfg, random, origin, height);
        } else {
            self.huge_brown_cap(cfg, random, origin, height);
        }
        // The stem provider is sampled at the origin for every stem block.
        for i in 0..height {
            let state = self.sample_provider(&cfg.stem, random, origin);
            self.place_mushroom_block([origin[0], origin[1] + i, origin[2]], state);
        }
        true
    }

    /// `HugeRedMushroomFeature.makeCap`.
    fn huge_red_cap(
        &mut self,
        cfg: &HugeMushroom,
        random: &mut WorldgenRandom,
        origin: [i32; 3],
        height: i32,
    ) {
        let inner = cfg.foliage_radius - 2;
        for dy in height - 3..=height {
            let radius = if dy < height {
                cfg.foliage_radius
            } else {
                cfg.foliage_radius - 1
            };
            for dx in -radius..=radius {
                for dz in -radius..=radius {
                    let x_edge = dx == -radius || dx == radius;
                    let z_edge = dz == -radius || dz == radius;
                    if dy < height && (x_edge || z_edge) {
                        continue;
                    }
                    let mut state = self.sample_provider(&cfg.cap, random, origin);
                    let has_all = ferrite_data::blocks::state(state).is_some_and(|(_, props)| {
                        ["up", "west", "east", "north", "south"]
                            .iter()
                            .all(|key| props.iter().any(|(k, _)| k == key))
                    });
                    if has_all {
                        state = set_property(
                            state,
                            "up",
                            if dy >= height - 1 { "true" } else { "false" },
                        );
                        state =
                            set_property(state, "west", if dx < -inner { "true" } else { "false" });
                        state =
                            set_property(state, "east", if dx > inner { "true" } else { "false" });
                        state = set_property(
                            state,
                            "north",
                            if dz < -inner { "true" } else { "false" },
                        );
                        state =
                            set_property(state, "south", if dz > inner { "true" } else { "false" });
                    }
                    self.place_mushroom_block(
                        [origin[0] + dx, origin[1] + dy, origin[2] + dz],
                        state,
                    );
                }
            }
        }
    }

    /// `HugeBrownMushroomFeature.makeCap`: one flat disc at `height`, corners removed.
    fn huge_brown_cap(
        &mut self,
        cfg: &HugeMushroom,
        random: &mut WorldgenRandom,
        origin: [i32; 3],
        height: i32,
    ) {
        let r = cfg.foliage_radius;
        for dx in -r..=r {
            for dz in -r..=r {
                let xn = dx == -r;
                let xp = dx == r;
                let zn = dz == -r;
                let zp = dz == r;
                let x_edge = xn || xp;
                let z_edge = zn || zp;
                if x_edge && z_edge {
                    continue;
                }
                let west = xn || (z_edge && dx == 1 - r);
                let east = xp || (z_edge && dx == r - 1);
                let north = zn || (x_edge && dz == 1 - r);
                let south = zp || (x_edge && dz == r - 1);
                let mut state = self.sample_provider(&cfg.cap, random, origin);
                let has_all = ferrite_data::blocks::state(state).is_some_and(|(_, props)| {
                    ["west", "east", "north", "south"]
                        .iter()
                        .all(|key| props.iter().any(|(k, _)| k == key))
                });
                if has_all {
                    state = set_property(state, "west", if west { "true" } else { "false" });
                    state = set_property(state, "east", if east { "true" } else { "false" });
                    state = set_property(state, "north", if north { "true" } else { "false" });
                    state = set_property(state, "south", if south { "true" } else { "false" });
                }
                self.place_mushroom_block(
                    [origin[0] + dx, origin[1] + height, origin[2] + dz],
                    state,
                );
            }
        }
    }

    /// `AbstractHugeMushroomFeature.placeMushroomBlock`.
    fn place_mushroom_block(&mut self, pos: [i32; 3], state: u16) {
        let replaceable = self
            .block_at(pos[0], pos[1], pos[2])
            .is_some_and(|existing| {
                ferrite_data::block_props::get(existing).is_air
                    || Self::tag_has("minecraft:replaceable_by_mushrooms", existing)
            });
        if replaceable {
            self.set_world_block(pos[0], pos[1], pos[2], state);
        }
    }

    /// One placed feature of a `coral_tree`/`coral_claw` config (`PlacedFeature.place`).
    fn place_sub(&mut self, sub: &SubPlaced, random: &mut WorldgenRandom, pos: [i32; 3]) -> bool {
        self.run_modifiers(&sub.modifiers, &sub.kind, None, random, 0, pos)
    }

    /// `CoralTreeFeature.place`.
    fn place_coral_tree(
        &mut self,
        sub: &SubPlaced,
        random: &mut WorldgenRandom,
        pos: [i32; 3],
    ) -> bool {
        const HORIZONTAL: [(i32, i32); 4] = [(0, -1), (1, 0), (0, 1), (-1, 0)];
        let mut cursor = pos;
        let trunk = random.next_i32_bound(3) + 1;
        for _ in 0..trunk {
            if !self.place_sub(sub, random, cursor) {
                // Vanilla reports success when a trunk block fails to place.
                return true;
            }
            cursor[1] += 1;
        }
        let top = cursor;
        let branches = random.next_i32_bound(3) + 2;
        let order = shuffle_horizontal(random);
        for &branch in &order[..branches as usize] {
            let (dx, dz) = HORIZONTAL[branch];
            cursor = top;
            cursor[0] += dx;
            cursor[2] += dz;
            let length = random.next_i32_bound(5) + 2;
            let mut placed = 0;
            for step in 0..length {
                if !self.place_sub(sub, random, cursor) {
                    break;
                }
                placed += 1;
                cursor[1] += 1;
                if step == 0 || (placed >= 2 && random.next_f32() < 0.25) {
                    cursor[0] += dx;
                    cursor[2] += dz;
                    placed = 0;
                }
            }
        }
        true
    }

    /// `CoralClawFeature.place`.
    fn place_coral_claw(
        &mut self,
        sub: &SubPlaced,
        random: &mut WorldgenRandom,
        pos: [i32; 3],
    ) -> bool {
        const HORIZONTAL: [(i32, i32); 4] = [(0, -1), (1, 0), (0, 1), (-1, 0)];
        if !self.place_sub(sub, random, pos) {
            return false;
        }
        let dir = random.next_i32_bound(4) as usize;
        let branches = random.next_i32_bound(2) + 2;
        let order = shuffle_pick(random, [dir, (dir + 1) % 4, (dir + 3) % 4]);
        for &branch in &order[..branches as usize] {
            let (dx, dz) = HORIZONTAL[branch];
            let mut cursor = pos;
            let length = random.next_i32_bound(2) + 1;
            cursor[0] += dx;
            cursor[2] += dz;
            // `grow` is a direction the claw crawls in: horizontal, or straight up.
            let (gx, gy, gz, height) = if branch == dir {
                (dx, 0, dz, random.next_i32_bound(3) + 2)
            } else {
                cursor[1] += 1;
                let up = random.next_i32_bound(2) == 0;
                let height = random.next_i32_bound(3) + 3;
                if up {
                    (0, 1, 0, height)
                } else {
                    (dx, 0, dz, height)
                }
            };
            for _ in 0..length {
                if !self.place_sub(sub, random, cursor) {
                    break;
                }
                cursor[0] += gx;
                cursor[1] += gy;
                cursor[2] += gz;
            }
            cursor[0] -= gx;
            cursor[1] -= gy;
            cursor[2] -= gz;
            cursor[1] += 1;
            for _ in 0..height {
                cursor[0] += dx;
                cursor[2] += dz;
                if !self.place_sub(sub, random, cursor) {
                    break;
                }
                if random.next_f32() < 0.25 {
                    cursor[1] += 1;
                }
            }
        }
        true
    }

    /// `BlockColumnFeature.place`.
    fn place_block_column(
        &mut self,
        col: &BlockColumn,
        random: &mut WorldgenRandom,
        origin: [i32; 3],
    ) {
        let mut heights: Vec<i32> = col.layers.iter().map(|l| l.height.sample(random)).collect();
        let mut total: i32 = heights.iter().sum();
        // Vanilla probes from the cell *above* the origin (`cursor.mutable().move(direction)`),
        // so a column may overwrite a plant that already sits at its origin.
        let mut cur = [origin[0], origin[1] + col.direction, origin[2]];
        let mut available = 0;
        while available < total && self.test(&col.allowed_placement, cur) {
            cur[1] += col.direction;
            available += 1;
        }
        if available < total {
            let mut excess = total - available;
            let mut idx = if col.prioritize_tip {
                0
            } else {
                heights.len().saturating_sub(1)
            };
            while excess > 0 && !heights.is_empty() {
                let cut = heights[idx].min(excess);
                heights[idx] -= cut;
                excess -= cut;
                if col.prioritize_tip {
                    if idx + 1 >= heights.len() {
                        break;
                    }
                    idx += 1;
                } else {
                    if idx == 0 {
                        break;
                    }
                    idx -= 1;
                }
            }
            total = available;
        }
        if total <= 0 {
            return;
        }
        let mut pos = origin;
        for (layer, h) in col.layers.iter().zip(heights) {
            for _ in 0..h {
                let state = self.sample_provider(&layer.state, random, pos);
                self.set_world_block(pos[0], pos[1], pos[2], state);
                pos[1] += col.direction;
            }
        }
    }

    /// `FallenTreeFeature.place`: places a 1-block stump and a fallen horizontal log of
    /// `log_length - 2` blocks in a random cardinal direction, matching vanilla 26.3.
    fn place_fallen_tree(
        &mut self,
        fallen: &FallenTree,
        random: &mut WorldgenRandom,
        origin: [i32; 3],
    ) {
        const DIRS: [([i32; 2], &str); 4] =
            [([0, -1], "z"), ([1, 0], "x"), ([0, 1], "z"), ([-1, 0], "x")];
        // Stump first (matches vanilla RNG order)
        let stump_st = self.sample_provider(&fallen.trunk_provider, random, origin);
        if self.tree_valid_pos(origin) {
            self.set_world_block(origin[0], origin[1], origin[2], stump_st);
        }
        let (dir, axis) = DIRS[random.next_i32_bound(4) as usize];
        let len = fallen.log_length.sample(random) - 2;
        if len <= 0 {
            return;
        }
        let gap = 2 + random.next_i32_bound(2);
        let mut start = [
            origin[0] + dir[0] * gap,
            origin[1] + 1,
            origin[2] + dir[1] * gap,
        ];
        // setGroundHeightForFallenLogStartPos
        for _ in 0..6 {
            let below = self.block_at(start[0], start[1] - 1, start[2]);
            let on_solid = below.is_some_and(|s| !ferrite_data::block_props::get(s).is_air);
            if on_solid && self.tree_valid_pos(start) {
                break;
            }
            start[1] -= 1;
        }
        // canPlaceEntireFallenLog
        let mut overhang = 0;
        for i in 0..len {
            let p = [start[0] + dir[0] * i, start[1], start[2] + dir[1] * i];
            if !self.tree_valid_pos(p) {
                return;
            }
            let solid_below = self
                .block_at(p[0], p[1] - 1, p[2])
                .is_some_and(|s| !ferrite_data::block_props::get(s).is_air);
            if solid_below {
                overhang = 0;
            } else {
                overhang += 1;
                if overhang > 2 {
                    return;
                }
            }
        }
        // placeFallenLog
        for i in 0..len {
            let p = [start[0] + dir[0] * i, start[1], start[2] + dir[1] * i];
            let st = set_property(
                self.sample_provider(&fallen.trunk_provider, random, p),
                "axis",
                axis,
            );
            self.set_world_block(p[0], p[1], p[2], st);
        }
    }

    /// `BlueIceFeature.place`: places blue ice clusters underneath/beside iceberg packed ice.
    fn place_blue_ice(&mut self, random: &mut WorldgenRandom, origin: [i32; 3]) {
        const SEA_LEVEL: i32 = 63;
        if origin[1] > SEA_LEVEL - 1 {
            return;
        }
        let water = ferrite_data::blocks::default_state("minecraft:water").unwrap_or(0);
        let packed_ice = ferrite_data::blocks::default_state("minecraft:packed_ice").unwrap_or(0);
        let ice = ferrite_data::blocks::default_state("minecraft:ice").unwrap_or(0);
        let blue_ice = ferrite_data::blocks::default_state("minecraft:blue_ice").unwrap_or(0);
        if blue_ice == 0 {
            return;
        }
        let is_water_block = |s: u16| {
            s == water
                || ferrite_data::blocks::state(s).is_some_and(|(n, _)| n == "minecraft:water")
        };
        let at_origin = self.block_at(origin[0], origin[1], origin[2]).unwrap_or(0);
        let below_origin = self
            .block_at(origin[0], origin[1] - 1, origin[2])
            .unwrap_or(0);
        if !is_water_block(at_origin) && !is_water_block(below_origin) {
            return;
        }
        const DIRS_NO_DOWN: [[i32; 3]; 5] =
            [[0, 1, 0], [0, 0, -1], [0, 0, 1], [-1, 0, 0], [1, 0, 0]];
        const DIRS_ALL: [[i32; 3]; 6] = [
            [0, -1, 0],
            [0, 1, 0],
            [0, 0, -1],
            [0, 0, 1],
            [-1, 0, 0],
            [1, 0, 0],
        ];
        let touches_packed = DIRS_NO_DOWN.iter().any(|d| {
            self.block_at(origin[0] + d[0], origin[1] + d[1], origin[2] + d[2]) == Some(packed_ice)
        });
        if !touches_packed {
            return;
        }
        let mut overlay: FxMap<[i32; 3], u16> = FxMap::default();
        overlay.insert(origin, blue_ice);
        self.set_world_block(origin[0], origin[1], origin[2], blue_ice);
        for _ in 0..200 {
            let dy = random.next_i32_bound(5) - random.next_i32_bound(6);
            let mut spread = 3;
            if dy < 2 {
                spread += dy / 2;
            }
            if spread < 1 {
                continue;
            }
            let dx = random.next_i32_bound(spread) - random.next_i32_bound(spread);
            let dz = random.next_i32_bound(spread) - random.next_i32_bound(spread);
            let p = [origin[0] + dx, origin[1] + dy, origin[2] + dz];
            let cur = overlay
                .get(&p)
                .copied()
                .or_else(|| self.block_at(p[0], p[1], p[2]))
                .unwrap_or(0);
            let replaceable = ferrite_data::block_props::get(cur).is_air
                || is_water_block(cur)
                || cur == packed_ice
                || cur == ice;
            if !replaceable {
                continue;
            }
            let adj_blue = DIRS_ALL.iter().any(|d| {
                let np = [p[0] + d[0], p[1] + d[1], p[2] + d[2]];
                let ns = overlay
                    .get(&np)
                    .copied()
                    .or_else(|| self.block_at(np[0], np[1], np[2]));
                ns == Some(blue_ice)
            });
            if adj_blue {
                overlay.insert(p, blue_ice);
                self.set_world_block(p[0], p[1], p[2], blue_ice);
            }
        }
    }

    /// `SpikeFeature.place`: ice spikes in `ice_spikes` biome.
    fn place_spike(&mut self, spike: &Spike, random: &mut WorldgenRandom, mut origin: [i32; 3]) {
        while origin[1] > self.min_y + 2
            && self
                .block_at(origin[0], origin[1], origin[2])
                .is_some_and(|s| ferrite_data::block_props::get(s).is_air)
        {
            origin[1] -= 1;
        }
        if !self.test(&spike.can_place_on, origin) {
            return;
        }
        origin[1] += random.next_i32_bound(4);
        let height = random.next_i32_bound(4) + 7;
        let width = height / 4 + random.next_i32_bound(2);
        if width > 1 && random.next_i32_bound(60) == 0 {
            origin[1] += 10 + random.next_i32_bound(30);
        }
        for dy in 0..height {
            let f = (1.0 - dy as f32 / height as f32) * width as f32;
            let rad = f.ceil() as i32;
            for dx in -rad..=rad {
                let fx = dx.abs() as f32 - 0.25;
                for dz in -rad..=rad {
                    let fz = dz.abs() as f32 - 0.25;
                    if (dx != 0 || dz != 0) && fx * fx + fz * fz > f * f {
                        continue;
                    }
                    if (dx == -rad || dx == rad || dz == -rad || dz == rad)
                        && random.next_f32() > 0.75
                    {
                        continue;
                    }
                    let p_up = [origin[0] + dx, origin[1] + dy, origin[2] + dz];
                    if self.test(&spike.can_replace, p_up)
                        && let Some(at) = self.index(p_up[0], p_up[1], p_up[2])
                    {
                        self.blocks[at] = spike.state;
                    }
                    if dy != 0 && rad > 1 {
                        let p_dn = [origin[0] + dx, origin[1] - dy, origin[2] + dz];
                        if self.test(&spike.can_replace, p_dn)
                            && let Some(at) = self.index(p_dn[0], p_dn[1], p_dn[2])
                        {
                            self.blocks[at] = spike.state;
                        }
                    }
                }
            }
        }
        let mut base_rad = (width - 1).clamp(0, 1);
        if base_rad < 0 {
            base_rad = 0;
        }
        for dx in -base_rad..=base_rad {
            for dz in -base_rad..=base_rad {
                let mut y = origin[1] - 1;
                let mut steps = 50;
                if dx.abs() == 1 && dz.abs() == 1 {
                    steps = random.next_i32_bound(5);
                }
                while y > 50 {
                    let p = [origin[0] + dx, y, origin[2] + dz];
                    let Some(st) = self.block_at(p[0], p[1], p[2]) else {
                        break;
                    };
                    if !self.test(&spike.can_replace, p) && st != spike.state {
                        break;
                    }
                    if let Some(at) = self.index(p[0], p[1], p[2]) {
                        self.blocks[at] = spike.state;
                    }
                    y -= 1;
                    steps -= 1;
                    if steps <= 0 {
                        y -= random.next_i32_bound(5) + 1;
                        steps = random.next_i32_bound(5);
                    }
                }
            }
        }
    }

    /// `MonsterRoomFeature.place`: underground dungeon room (cobblestone/mossy floor + spawner + up
    /// to 2 chests), matching vanilla 26.3 checks and RNG order.
    fn place_monster_room(&mut self, random: &mut WorldgenRandom, origin: [i32; 3]) {
        let rx = random.next_i32_bound(2) + 2;
        let min_x = -rx - 1;
        let max_x = rx + 1;
        let rz = random.next_i32_bound(2) + 2;
        let min_z = -rz - 1;
        let max_z = rz + 1;

        let is_solid = |w: &Self, x: i32, y: i32, z: i32| -> bool {
            w.block_at(x, y, z)
                .is_some_and(|s| !ferrite_data::block_props::get(s).is_air && !is_fluid_state(s))
        };
        let is_empty = |w: &Self, x: i32, y: i32, z: i32| -> bool {
            w.block_at(x, y, z)
                .is_some_and(|s| ferrite_data::block_props::get(s).is_air)
        };

        let mut openings = 0;
        for dx in min_x..=max_x {
            for dy in -1..=4 {
                for dz in min_z..=max_z {
                    let (wx, wy, wz) = (origin[0] + dx, origin[1] + dy, origin[2] + dz);
                    let solid = is_solid(self, wx, wy, wz);
                    if dy == -1 && !solid {
                        return;
                    }
                    if dy == 4 && !solid {
                        return;
                    }
                    if (dx == min_x || dx == max_x || dz == min_z || dz == max_z)
                        && dy == 0
                        && is_empty(self, wx, wy, wz)
                        && is_empty(self, wx, wy + 1, wz)
                    {
                        openings += 1;
                    }
                }
            }
        }
        if !(1..=5).contains(&openings) {
            return;
        }
        let cave_air = ferrite_data::blocks::default_state("minecraft:cave_air").unwrap_or(0);
        let cobble = ferrite_data::blocks::default_state("minecraft:cobblestone").unwrap_or(0);
        let mossy = ferrite_data::blocks::default_state("minecraft:mossy_cobblestone").unwrap_or(0);
        let chest = ferrite_data::blocks::default_state("minecraft:chest").unwrap_or(0);
        let spawner = ferrite_data::blocks::default_state("minecraft:spawner").unwrap_or(0);
        let cannot_replace = |s: u16| Self::tag_has("minecraft:features_cannot_replace", s);

        for dx in min_x..=max_x {
            for dy in (-1..=3).rev() {
                for dz in min_z..=max_z {
                    let (wx, wy, wz) = (origin[0] + dx, origin[1] + dy, origin[2] + dz);
                    let cur = self.block_at(wx, wy, wz).unwrap_or(0);
                    let on_shell =
                        dx == min_x || dy == -1 || dz == min_z || dx == max_x || dz == max_z;
                    if on_shell {
                        if wy >= self.min_y && !is_solid(self, wx, wy - 1, wz) {
                            self.set_world_block(wx, wy, wz, cave_air);
                        } else if is_solid(self, wx, wy, wz) && cur != chest && !cannot_replace(cur)
                        {
                            let st = if dy == -1 && random.next_i32_bound(4) != 0 {
                                mossy
                            } else {
                                cobble
                            };
                            self.set_world_block(wx, wy, wz, st);
                        }
                    } else if cur != chest && cur != spawner && !cannot_replace(cur) {
                        self.set_world_block(wx, wy, wz, cave_air);
                    }
                }
            }
        }
        // Up to 2 chests along walls
        for _ in 0..2 {
            for _ in 0..3 {
                let cx = origin[0] + random.next_i32_bound(rx * 2 + 1) - rx;
                let cy = origin[1];
                let cz = origin[2] + random.next_i32_bound(rz * 2 + 1) - rz;
                if is_empty(self, cx, cy, cz) {
                    let adj_solid = [[-1, 0], [1, 0], [0, -1], [0, 1]]
                        .iter()
                        .filter(|d| is_solid(self, cx + d[0], cy, cz + d[1]))
                        .count();
                    if adj_solid == 1 {
                        let loot_seed = random.next_i64();
                        self.set_world_block(cx, cy, cz, chest);
                        if self.index(cx, cy, cz).is_some() {
                            self.scratch.block_entities.push((
                                [cx, cy, cz],
                                super::decorate::DecoratedBlockEntity::LootChest {
                                    loot_table: "minecraft:chests/simple_dungeon",
                                    seed: loot_seed,
                                },
                            ));
                        }
                        break;
                    }
                }
            }
        }
        // Center spawner
        const MOBS: [&str; 4] = [
            "minecraft:skeleton",
            "minecraft:zombie",
            "minecraft:zombie",
            "minecraft:spider",
        ];
        let entity_id = MOBS[random.next_i32_bound(4) as usize];
        let at_origin = self.block_at(origin[0], origin[1], origin[2]).unwrap_or(0);
        if !cannot_replace(at_origin) {
            self.set_world_block(origin[0], origin[1], origin[2], spawner);
            if self.index(origin[0], origin[1], origin[2]).is_some() {
                self.scratch.block_entities.push((
                    origin,
                    super::decorate::DecoratedBlockEntity::MobSpawner { entity_id },
                ));
            }
        }
    }

    /// `SnowAndFreezeFeature.place`: step 10 (`top_layer_modification`), freezes exposed cold
    /// water to `ice`, places 1-layer `snow` on snowable surfaces, and sets `snowy=true` below.
    fn place_freeze_top_layer(&mut self, origin: [i32; 3]) {
        const SEA_LEVEL: i32 = 63;
        let ice = ferrite_data::blocks::default_state("minecraft:ice").unwrap_or(0);
        let snow = ferrite_data::blocks::default_state("minecraft:snow").unwrap_or(0);
        let max_y = self.min_y + self.depth - 1;
        for lx in 0..16 {
            for lz in 0..16 {
                let wx = origin[0] + lx;
                let wz = origin[2] + lz;
                let top_y = self.heightmap_at(HeightmapKind::MotionBlocking, wx, wz);
                let below_y = top_y - 1;
                let biome_name = self.host.biome(wx, top_y, wz);
                let Some(&climate) = self.climates.get(&biome_name) else {
                    continue;
                };
                // shouldFreeze(level, belowPos, false)
                if below_y >= self.min_y
                    && below_y <= max_y
                    && biome_temperature(climate, wx, below_y, wz, SEA_LEVEL) < 0.15
                    && let Some(below_st) = self.block_at(wx, below_y, wz)
                    && is_water_source(below_st)
                    && let Some(at) = self.index(wx, below_y, wz)
                {
                    self.blocks[at] = ice;
                }
                // shouldSnow(level, topPos)
                if climate.has_precipitation
                    && top_y >= self.min_y
                    && top_y <= max_y
                    && biome_temperature(climate, wx, top_y, wz, SEA_LEVEL) < 0.15
                {
                    let top_st = self.block_at(wx, top_y, wz).unwrap_or(0);
                    let top_ok = ferrite_data::block_props::get(top_st).is_air || top_st == snow;
                    if top_ok
                        && let Some(below_st) = self.block_at(wx, below_y, wz)
                        && self.snow_can_survive_on(below_st)
                        && let Some(top_at) = self.index(wx, top_y, wz)
                    {
                        self.blocks[top_at] = snow;
                        let snowy_below = set_property(below_st, "snowy", "true");
                        if snowy_below != below_st
                            && let Some(below_at) = self.index(wx, below_y, wz)
                        {
                            self.blocks[below_at] = snowy_below;
                        }
                    }
                }
            }
        }
    }

    fn snow_can_survive_on(&self, below: u16) -> bool {
        if Self::tag_has("minecraft:cannot_support_snow_layer", below) {
            return false;
        }
        if Self::tag_has("minecraft:support_override_snow_layer", below) {
            return true;
        }
        let props = ferrite_data::block_props::get(below);
        if props.is_air || is_fluid_state(below) {
            return false;
        }
        // Full top collision face: solid full blocks and leaves, excluding non-full plants/slabs/etc.
        let Some((name, _)) = ferrite_data::blocks::state(below) else {
            return false;
        };
        if name.ends_with("_leaves") {
            return true;
        }
        props.can_occlude
    }

    /// `ScatteredOreFeature.place`: `ore_ancient_debris_large` / `ore_debris_small`.
    fn place_scattered_ore(&mut self, ore: &Ore, random: &mut WorldgenRandom, origin: [i32; 3]) {
        let count = random.next_i32_bound(ore.size + 1);
        for i in 0..count {
            let spread = i.min(7);
            let axis = |r: &mut WorldgenRandom| {
                ((r.next_f32() - r.next_f32()) * spread as f32).round() as i32
            };
            let p = [
                origin[0] + axis(random),
                origin[1] + axis(random),
                origin[2] + axis(random),
            ];
            let Some(cur) = self.block_at(p[0], p[1], p[2]) else {
                continue;
            };
            for target in &ore.targets {
                if !self.rule_matches(&target.rule, cur, p[1]) {
                    continue;
                }
                if ore.discard > 0.0
                    && self.adjacent_to_air(p[0], p[1], p[2])
                    && (ore.discard >= 1.0 || random.next_f32() < ore.discard)
                {
                    break;
                }
                if let Some(at) = self.index(p[0], p[1], p[2]) {
                    self.blocks[at] = target.state;
                }
                break;
            }
        }
    }

    fn adjacent_to_air(&self, x: i32, y: i32, z: i32) -> bool {
        const DIRS: [[i32; 3]; 6] = [
            [-1, 0, 0],
            [1, 0, 0],
            [0, -1, 0],
            [0, 1, 0],
            [0, 0, -1],
            [0, 0, 1],
        ];
        DIRS.iter().any(|d| {
            self.block_at(x + d[0], y + d[1], z + d[2])
                .is_some_and(|s| ferrite_data::block_props::get(s).is_air)
        })
    }

    /// `UnderwaterMagmaFeature.place`: underwater ravine/cave magma patches.
    fn place_underwater_magma(
        &mut self,
        cfg: &UnderwaterMagma,
        random: &mut WorldgenRandom,
        origin: [i32; 3],
    ) {
        let magma = ferrite_data::blocks::default_state("minecraft:magma_block").unwrap_or(0);
        if magma == 0 {
            return;
        }
        let is_water =
            |s: u16| ferrite_data::blocks::state(s).is_some_and(|(n, _)| n == "minecraft:water");
        let (ox, oz) = (origin[0], origin[2]);
        // `findFloor` = `Column.scan(DOWN)` from the origin: the origin must be water and the
        // scan stops at the first non-water block below it (`floor_search_range - 1` steps).
        if !self.block_at(ox, origin[1], oz).is_some_and(is_water) {
            return;
        }
        let mut y = origin[1];
        for _ in 1..cfg.floor_search_range {
            if !self.block_at(ox, y, oz).is_some_and(is_water) {
                break;
            }
            y -= 1;
        }
        if self.block_at(ox, y, oz).is_none_or(is_water) {
            return;
        }
        let r = cfg.placement_radius;
        for dx in -r..=r {
            for dy in -r..=r {
                for dz in -r..=r {
                    if random.next_f32() >= cfg.placement_probability {
                        continue;
                    }
                    let p = [ox + dx, y + dy, oz + dz];
                    if !self.underwater_magma_can_place(p) {
                        continue;
                    }
                    self.set_world_block(p[0], p[1], p[2], magma);
                }
            }
        }
    }

    /// `UnderwaterMagmaFeature.isValidPlacement`: a non-air, non-water block none of whose faces
    /// towards the water pocket are fully occluded.
    fn underwater_magma_can_place(&self, p: [i32; 3]) -> bool {
        let Some(state) = self.block_at(p[0], p[1], p[2]) else {
            return false;
        };
        if ferrite_data::block_props::get(state).is_air || Self::is_water_state(state) {
            return false;
        }
        // The block below must not show its top face (the magma sits on the pool floor).
        if self.magma_face_visible([p[0], p[1] - 1, p[2]]) {
            return false;
        }
        const HORIZONTAL: [[i32; 3]; 4] = [[-1, 0, 0], [1, 0, 0], [0, 0, -1], [0, 0, 1]];
        HORIZONTAL
            .iter()
            .all(|d| !self.magma_face_visible([p[0] + d[0], p[1], p[2] + d[2]]))
    }

    /// `UnderwaterMagmaFeature.isVisibleFromOutside`: the face occlusion shape is empty or is not
    /// the full block shape, so an opaque full cube hides the face.
    fn magma_face_visible(&self, p: [i32; 3]) -> bool {
        self.block_at(p[0], p[1], p[2])
            .is_none_or(|s| !ferrite_data::block_props::get(s).full_occlusion)
    }

    fn is_water_state(state: u16) -> bool {
        ferrite_data::blocks::state(state).is_some_and(|(n, _)| n == "minecraft:water")
    }

    /// `SteppedColumnClusterFeature.canPlaceAt`.
    fn stepped_can_place_at(&self, cfg: &SteppedColumnCluster, pos: [i32; 3]) -> bool {
        if !self.test(&cfg.can_replace, pos) {
            return false;
        }
        self.block_at(pos[0], pos[1] - 1, pos[2]).is_some_and(|s| {
            !ferrite_data::block_props::get(s).is_air
                && !cfg
                    .cannot_place_on
                    .get(usize::from(s))
                    .copied()
                    .unwrap_or(false)
        })
    }

    /// `SteppedColumnClusterFeature.place`: `BlockPos.randomBetweenClosed` over the cluster, each
    /// column placed by `placeColumn`.
    fn place_stepped_column_cluster(
        &mut self,
        cfg: &SteppedColumnCluster,
        random: &mut WorldgenRandom,
        origin: [i32; 3],
    ) {
        if !self.stepped_can_place_at(cfg, origin) {
            return;
        }
        let height = cfg.height.sample(random);
        let reach = height.min(cfg.cluster_reach.sample(random));
        let count = cfg.column_count.sample(random);
        let width = 2 * reach + 1;
        for _ in 0..count {
            let pos = [
                origin[0] - reach + random.next_i32_bound(width),
                origin[1] + random.next_i32_bound(1),
                origin[2] - reach + random.next_i32_bound(width),
            ];
            let dist = (pos[0] - origin[0]).abs()
                + (pos[1] - origin[1]).abs()
                + (pos[2] - origin[2]).abs();
            let blocks_y = height - dist;
            if blocks_y < 0 {
                continue;
            }
            let column_reach = cfg.column_reach.sample(random);
            self.place_stepped_column(cfg, random, pos, blocks_y, column_reach);
        }
    }

    /// `SteppedColumnClusterFeature.placeColumn` (with `findSurface` and `findAir`).
    fn place_stepped_column(
        &mut self,
        cfg: &SteppedColumnCluster,
        random: &mut WorldgenRandom,
        origin: [i32; 3],
        column_height: i32,
        reach: i32,
    ) {
        // `BlockPos.betweenClosed` walks x fastest, then y, then z.
        for dz in -reach..=reach {
            for dx in -reach..=reach {
                let pos = [origin[0] + dx, origin[1], origin[2] + dz];
                let step_limit = dx.abs() + dz.abs();
                let mut cursor = pos;
                let found = if self.test(&cfg.can_replace, pos) {
                    // `findSurface`
                    let mut limit = step_limit;
                    let mut found = false;
                    while cursor[1] > self.min_y + 1 && limit > 0 {
                        limit -= 1;
                        if self.stepped_can_place_at(cfg, cursor) {
                            found = true;
                            break;
                        }
                        cursor[1] -= 1;
                    }
                    found
                } else {
                    // `findAir`
                    let mut limit = step_limit;
                    let mut found = false;
                    while limit > 0 {
                        limit -= 1;
                        let state = self.block_at(cursor[0], cursor[1], cursor[2]);
                        if state.is_some_and(|s| {
                            cfg.cannot_place_on
                                .get(usize::from(s))
                                .copied()
                                .unwrap_or(false)
                        }) {
                            break;
                        }
                        if state.is_some_and(|s| ferrite_data::block_props::get(s).is_air) {
                            found = true;
                            break;
                        }
                        cursor[1] += 1;
                    }
                    found
                };
                if !found {
                    continue;
                }
                for _ in 0..=(column_height - step_limit / 2) {
                    if self.test(&cfg.can_replace, cursor) {
                        let state = self.sample_provider(&cfg.block, random, cursor);
                        self.set_world_block(cursor[0], cursor[1], cursor[2], state);
                        cursor[1] += 1;
                    } else if self.test(&cfg.continue_through, cursor) {
                        cursor[1] += 1;
                    } else {
                        break;
                    }
                }
            }
        }
    }

    /// `BlockBlobFeature.place`: `forest_rock` mossy cobblestone boulders.
    fn place_block_blob(
        &mut self,
        cfg: &BlockBlob,
        random: &mut WorldgenRandom,
        mut origin: [i32; 3],
    ) {
        while origin[1] > self.min_y + 3 {
            if self.test(&cfg.can_place_on, [origin[0], origin[1] - 1, origin[2]]) {
                break;
            }
            origin[1] -= 1;
        }
        if origin[1] <= self.min_y + 3 {
            return;
        }
        for _ in 0..3 {
            let rx = random.next_i32_bound(2);
            let ry = random.next_i32_bound(2);
            let rz = random.next_i32_bound(2);
            let rad = (rx + ry + rz) as f32 * 0.333 + 0.5;
            let rad_sq = rad * rad;
            for dx in -rx..=rx {
                for dy in -ry..=ry {
                    for dz in -rz..=rz {
                        if (dx * dx + dy * dy + dz * dz) as f32 <= rad_sq
                            && let Some(at) =
                                self.index(origin[0] + dx, origin[1] + dy, origin[2] + dz)
                        {
                            self.blocks[at] = cfg.state;
                        }
                    }
                }
            }
            origin[0] += -1 + random.next_i32_bound(2);
            origin[1] -= random.next_i32_bound(2);
            origin[2] += -1 + random.next_i32_bound(2);
        }
    }

    /// `BambooFeature.place`: bamboo stalks + optional podzol patch.
    fn place_bamboo(&mut self, probability: f32, random: &mut WorldgenRandom, origin: [i32; 3]) {
        if !self
            .block_at(origin[0], origin[1], origin[2])
            .is_some_and(|s| ferrite_data::block_props::get(s).is_air)
        {
            return;
        }
        let below = self
            .block_at(origin[0], origin[1] - 1, origin[2])
            .unwrap_or(0);
        if !Self::tag_has("minecraft:bamboo_plantable_on", below)
            && !Self::tag_has("minecraft:supports_vegetation", below)
        {
            return;
        }
        let height = random.next_i32_bound(12) + 5;
        let podzol = ferrite_data::blocks::default_state("minecraft:podzol").unwrap_or(0);
        if random.next_f32() < probability && podzol != 0 {
            let rad = random.next_i32_bound(4) + 1;
            for wx in origin[0] - rad..=origin[0] + rad {
                for wz in origin[2] - rad..=origin[2] + rad {
                    let dx = wx - origin[0];
                    let dz = wz - origin[2];
                    if dx * dx + dz * dz <= rad * rad {
                        let top = self.heightmap_at(HeightmapKind::WorldSurfaceWg, wx, wz) - 1;
                        if let Some(st) = self.block_at(wx, top, wz)
                            && Self::tag_has("minecraft:dirt", st)
                            && let Some(at) = self.index(wx, top, wz)
                        {
                            self.blocks[at] = podzol;
                        }
                    }
                }
            }
        }
        let bamboo_none = ferrite_data::blocks::default_state("minecraft:bamboo").unwrap_or(0);
        let bamboo_large = set_property(bamboo_none, "leaves", "large");
        let bamboo_small = set_property(bamboo_none, "leaves", "small");
        let bamboo_top = set_property(bamboo_large, "stage", "1");
        let mut h = 0;
        for i in 0..height {
            let y = origin[1] + i;
            if !self
                .block_at(origin[0], y, origin[2])
                .is_some_and(|s| ferrite_data::block_props::get(s).is_air)
            {
                break;
            }
            if let Some(at) = self.index(origin[0], y, origin[2]) {
                self.blocks[at] = bamboo_none;
            }
            h = i + 1;
        }
        if h >= 3 {
            if let Some(at) = self.index(origin[0], origin[1] + h - 1, origin[2]) {
                self.blocks[at] = bamboo_top;
            }
            if let Some(at) = self.index(origin[0], origin[1] + h - 2, origin[2]) {
                self.blocks[at] = bamboo_large;
            }
            if let Some(at) = self.index(origin[0], origin[1] + h - 3, origin[2]) {
                self.blocks[at] = bamboo_small;
            }
        }
    }

    /// `VinesFeature.place`: places a vine on the first solid adjacent horizontal face.
    fn place_vines(&mut self, origin: [i32; 3]) {
        if !self
            .block_at(origin[0], origin[1], origin[2])
            .is_some_and(|s| ferrite_data::block_props::get(s).is_air)
        {
            return;
        }
        let vine = ferrite_data::blocks::default_state("minecraft:vine").unwrap_or(0);
        if vine == 0 {
            return;
        }
        const DIRS: [([i32; 3], &str); 4] = [
            ([0, 0, -1], "north"),
            ([0, 0, 1], "south"),
            ([-1, 0, 0], "west"),
            ([1, 0, 0], "east"),
        ];
        for (d, face) in DIRS {
            if self
                .block_at(origin[0] + d[0], origin[1] + d[1], origin[2] + d[2])
                .is_some_and(|s| ferrite_data::block_props::get(s).can_occlude)
            {
                self.set_world_block(
                    origin[0],
                    origin[1],
                    origin[2],
                    set_property(vine, face, "true"),
                );
                return;
            }
        }
    }

    /// `MultifaceGrowthFeature.place` with the default `MultifaceSpreader` (`glow_lichen`).
    fn place_multiface_growth(
        &mut self,
        cfg: &MultifaceGrowth,
        random: &mut WorldgenRandom,
        origin: [i32; 3],
    ) {
        let name = ferrite_data::blocks::state(cfg.block).map_or("", |(n, _)| n);
        let air_or_water = |s: u16| {
            ferrite_data::block_props::get(s).is_air
                || ferrite_data::blocks::state(s).is_some_and(|(n, _)| n == "minecraft:water")
        };
        let Some(here) = self.block_at(origin[0], origin[1], origin[2]) else {
            return;
        };
        if !air_or_water(here) {
            return;
        }
        // `validDirections`: up, down, then the horizontal plane (north, east, south, west);
        // directions are indices into `MF_DIRECTIONS`.
        let mut valid: Vec<usize> = Vec::new();
        if cfg.can_place_on_ceiling {
            valid.push(1);
        }
        if cfg.can_place_on_floor {
            valid.push(0);
        }
        if cfg.can_place_on_wall {
            valid.extend([2, 5, 3, 4]);
        }
        let mut search = valid.clone();
        shuffle_list(&mut search, random);
        if self.mf_place_growth(cfg, origin, here, random, &search) {
            return;
        }
        for &direction in &search {
            let mut placement: Vec<usize> = valid
                .iter()
                .copied()
                .filter(|&d| d != (direction ^ 1))
                .collect();
            shuffle_list(&mut placement, random);
            // Vanilla re-derives the position from the origin on every step, so the range only
            // repeats the same test.
            let step = MF_DIRECTIONS[direction].1;
            let pos = [
                origin[0] + step[0],
                origin[1] + step[1],
                origin[2] + step[2],
            ];
            let Some(state) = self.block_at(pos[0], pos[1], pos[2]) else {
                continue;
            };
            let is_block = ferrite_data::blocks::state(state).is_some_and(|(n, _)| n == name);
            if !air_or_water(state) && !is_block {
                continue;
            }
            if self.mf_place_growth(cfg, pos, state, random, &placement) {
                return;
            }
        }
    }

    /// `MultifaceGrowthFeature.placeGrowthIfPossible`.
    fn mf_place_growth(
        &mut self,
        cfg: &MultifaceGrowth,
        pos: [i32; 3],
        old: u16,
        random: &mut WorldgenRandom,
        directions: &[usize],
    ) -> bool {
        for &direction in directions {
            let step = MF_DIRECTIONS[direction].1;
            let neighbour = self.block_at(pos[0] + step[0], pos[1] + step[1], pos[2] + step[2]);
            let allowed = neighbour
                .and_then(ferrite_data::blocks::state)
                .is_some_and(|(n, _)| cfg.can_be_placed_on.contains(n));
            if !allowed {
                continue;
            }
            let Some(new_state) = self.mf_state_for_placement(cfg, old, pos, direction) else {
                return false;
            };
            self.set_world_block(pos[0], pos[1], pos[2], new_state);
            if random.next_f32() < cfg.chance_of_spreading {
                self.mf_spread_toward_random_direction(cfg, new_state, pos, direction, random);
            }
            return true;
        }
        false
    }

    fn mf_has_face(state: u16, direction: usize) -> bool {
        ferrite_data::blocks::state(state).is_some_and(|(_, props)| {
            props
                .iter()
                .any(|(k, v)| *k == MF_DIRECTIONS[direction].0 && *v == "true")
        })
    }

    /// `MultifaceBlock.canAttachTo`: the neighbour's face towards the block is full.
    fn mf_can_attach(&self, pos: [i32; 3], direction: usize) -> bool {
        let step = MF_DIRECTIONS[direction].1;
        self.block_at(pos[0] + step[0], pos[1] + step[1], pos[2] + step[2])
            .is_some_and(|s| {
                let props = ferrite_data::block_props::get(s);
                props.full_collision || props.full_occlusion
            })
    }

    /// `MultifaceBlock.getStateForPlacement(oldState, level, pos, direction)`.
    fn mf_state_for_placement(
        &self,
        cfg: &MultifaceGrowth,
        old: u16,
        pos: [i32; 3],
        direction: usize,
    ) -> Option<u16> {
        let name = ferrite_data::blocks::state(cfg.block).map(|(n, _)| n)?;
        let old_is_block = ferrite_data::blocks::state(old).is_some_and(|(n, _)| n == name);
        if (old_is_block && Self::mf_has_face(old, direction))
            || !self.mf_can_attach(pos, direction)
        {
            return None;
        }
        let base = if old_is_block {
            old
        } else if is_water_source(old) {
            set_property(cfg.block, "waterlogged", "true")
        } else {
            cfg.block
        };
        Some(set_property(base, MF_DIRECTIONS[direction].0, "true"))
    }

    /// `MultifaceSpreader.spreadFromFaceTowardRandomDirection`: the first direction (in shuffled
    /// order) that spreads wins.
    fn mf_spread_toward_random_direction(
        &mut self,
        cfg: &MultifaceGrowth,
        state: u16,
        pos: [i32; 3],
        from_face: usize,
        random: &mut WorldgenRandom,
    ) {
        let mut order: Vec<usize> = (0..6).collect();
        shuffle_list(&mut order, random);
        for spread in order {
            if self.mf_spread_toward(cfg, state, pos, from_face, spread) {
                return;
            }
        }
    }

    /// `MultifaceSpreader.spreadFromFaceTowardDirection`.
    fn mf_spread_toward(
        &mut self,
        cfg: &MultifaceGrowth,
        state: u16,
        pos: [i32; 3],
        from_face: usize,
        spread: usize,
    ) -> bool {
        if spread / 2 == from_face / 2
            || !Self::mf_has_face(state, from_face)
            || Self::mf_has_face(state, spread)
        {
            return false;
        }
        let add = |p: [i32; 3], d: usize| {
            let s = MF_DIRECTIONS[d].1;
            [p[0] + s[0], p[1] + s[1], p[2] + s[2]]
        };
        // `SAME_POSITION`, `SAME_PLANE`, `WRAP_AROUND`.
        let candidates = [
            (pos, spread),
            (add(pos, spread), from_face),
            (add(add(pos, spread), from_face), spread ^ 1),
        ];
        let name = ferrite_data::blocks::state(cfg.block).map_or("", |(n, _)| n);
        for (target, face) in candidates {
            let Some(existing) = self.block_at(target[0], target[1], target[2]) else {
                continue;
            };
            let replaceable = ferrite_data::block_props::get(existing).is_air
                || ferrite_data::blocks::state(existing).is_some_and(|(n, _)| {
                    n == name || (n == "minecraft:water" && is_water_source(existing))
                });
            if !replaceable
                || self
                    .mf_state_for_placement(cfg, existing, target, face)
                    .is_none()
            {
                continue;
            }
            let Some(new_state) = self.mf_state_for_placement(cfg, existing, target, face) else {
                continue;
            };
            self.set_world_block(target[0], target[1], target[2], new_state);
            return true;
        }
        false
    }

    fn is_air_state(st: u16) -> bool {
        ferrite_data::blocks::state(st).is_some_and(|(name, _)| {
            matches!(
                name,
                "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air"
            )
        })
    }

    /// `SculkPatchFeature.canSpreadFrom`: origin must be air/water/sculk_vein and touch a solid face.
    fn can_spread_sculk_from(&self, origin: [i32; 3], vein: u16) -> bool {
        let Some(origin_st) = self.block_at(origin[0], origin[1], origin[2]) else {
            return false;
        };
        let origin_open = Self::is_air_state(origin_st)
            || origin_st == vein
            || ferrite_data::blocks::state(origin_st)
                .is_some_and(|(name, _)| name == "minecraft:water");
        if !origin_open {
            return false;
        }
        for [dx, dy, dz] in [
            [1, 0, 0],
            [-1, 0, 0],
            [0, 1, 0],
            [0, -1, 0],
            [0, 0, 1],
            [0, 0, -1],
        ] {
            if let Some(st) = self.block_at(origin[0] + dx, origin[1] + dy, origin[2] + dz)
                && !Self::is_air_state(st)
                && ferrite_data::block_props::get(st).can_occlude
            {
                return true;
            }
        }
        false
    }

    /// `SculkPatchFeature.place`: honors `canSpreadFrom`, `growth_rounds`, `spread_rounds`,
    /// `#sculk_replaceable_world_gen`, `sculk_vein`, `sculk_sensor`, `sculk_shrieker[can_summon=true]`,
    /// `extra_rare_growths`, and `catalyst_chance`.
    #[allow(clippy::too_many_arguments)]
    fn place_sculk_patch(
        &mut self,
        charge_count: i32,
        amount_per_charge: i32,
        spread_attempts: i32,
        growth_rounds: i32,
        spread_rounds: i32,
        catalyst_chance: f32,
        extra_rare_growths: (i32, i32),
        random: &mut WorldgenRandom,
        origin: [i32; 3],
    ) {
        let sculk = ferrite_data::blocks::default_state("minecraft:sculk").unwrap_or(0);
        if sculk == 0 {
            return;
        }
        let vein_down = ferrite_data::blocks::state_id(
            "minecraft:sculk_vein",
            &[
                ("down", "true"),
                ("east", "false"),
                ("north", "false"),
                ("south", "false"),
                ("up", "false"),
                ("waterlogged", "false"),
                ("west", "false"),
            ],
        )
        .or_else(|| ferrite_data::blocks::default_state("minecraft:sculk_vein"))
        .unwrap_or(0);
        let sensor = ferrite_data::blocks::default_state("minecraft:sculk_sensor").unwrap_or(0);
        let shrieker = ferrite_data::blocks::state_id(
            "minecraft:sculk_shrieker",
            &[
                ("can_summon", "true"),
                ("shrieking", "false"),
                ("waterlogged", "false"),
            ],
        )
        .or_else(|| ferrite_data::blocks::default_state("minecraft:sculk_shrieker"))
        .unwrap_or(0);
        let catalyst = ferrite_data::blocks::default_state("minecraft:sculk_catalyst").unwrap_or(0);

        if !self.can_spread_sculk_from(origin, vein_down) {
            return;
        }
        let total_rounds = (growth_rounds.max(0) + spread_rounds.max(0)).max(1);
        let is_replaceable = |st: u16| {
            Self::tag_has("minecraft:sculk_replaceable_world_gen", st)
                || Self::tag_has("minecraft:sculk_replaceable", st)
        };
        let mut placed_sculk: Vec<[i32; 3]> = Vec::new();
        for round in 0..total_rounds {
            let is_growth_round = round < growth_rounds.max(0);
            let mut cursors: Vec<([i32; 3], i32)> = (0..charge_count.max(1))
                .map(|_| (origin, amount_per_charge.max(1)))
                .collect();
            for _ in 0..spread_attempts.max(1) {
                let mut any_active = false;
                for (cur, charge) in &mut cursors {
                    if *charge <= 0 {
                        continue;
                    }
                    any_active = true;
                    let nx = cur[0] + random.next_i32_bound(3) - 1;
                    let ny = cur[1] + random.next_i32_bound(3) - 1;
                    let nz = cur[2] + random.next_i32_bound(3) - 1;
                    let next = [nx, ny, nz];
                    if let Some(st) = self.block_at(nx, ny, nz) {
                        if is_replaceable(st) && self.adjacent_to_air(nx, ny, nz) {
                            self.set_world_block(nx, ny, nz, sculk);
                            placed_sculk.push(next);
                            *cur = next;
                            *charge -= 1;
                            if let Some(above) = self.block_at(nx, ny + 1, nz)
                                && Self::is_air_state(above)
                            {
                                if is_growth_round {
                                    let roll = random.next_i32_bound(11);
                                    if roll == 0 && shrieker != 0 {
                                        self.set_world_block(nx, ny + 1, nz, shrieker);
                                    } else if roll <= 2 && sensor != 0 {
                                        self.set_world_block(nx, ny + 1, nz, sensor);
                                    } else if vein_down != 0 && random.next_i32_bound(3) == 0 {
                                        self.set_world_block(nx, ny + 1, nz, vein_down);
                                    }
                                } else if vein_down != 0 && random.next_i32_bound(3) == 0 {
                                    self.set_world_block(nx, ny + 1, nz, vein_down);
                                }
                            }
                        } else if st == sculk || Self::is_air_state(st) {
                            *cur = next;
                        }
                    }
                }
                if !any_active {
                    break;
                }
            }
        }

        if extra_rare_growths.1 > 0 && shrieker != 0 && !placed_sculk.is_empty() {
            let span = (extra_rare_growths.1 - extra_rare_growths.0).max(0) + 1;
            let extra_count = extra_rare_growths.0 + random.next_i32_bound(span);
            for _ in 0..extra_count.max(0) {
                let p = placed_sculk[random.next_i32_bound(placed_sculk.len() as i32) as usize];
                if self
                    .block_at(p[0], p[1] + 1, p[2])
                    .is_some_and(Self::is_air_state)
                {
                    self.set_world_block(p[0], p[1] + 1, p[2], shrieker);
                }
            }
        }

        if catalyst != 0 && random.next_f32() < catalyst_chance {
            if let Some(st) = self.block_at(origin[0], origin[1] - 1, origin[2])
                && st == sculk
                && self
                    .block_at(origin[0], origin[1], origin[2])
                    .is_some_and(Self::is_air_state)
            {
                self.set_world_block(origin[0], origin[1], origin[2], catalyst);
            } else if let Some(&p) = placed_sculk.first()
                && self
                    .block_at(p[0], p[1] + 1, p[2])
                    .is_some_and(Self::is_air_state)
            {
                self.set_world_block(p[0], p[1] + 1, p[2], catalyst);
            }
        }
    }

    fn speleo_is_base(&self, state: u16, b: &SpeleothemBlocks) -> bool {
        ferrite_data::blocks::state(state).is_some_and(|(name, _)| name == b.base_name)
            || b.replaceable
                .get(usize::from(state))
                .copied()
                .unwrap_or(false)
    }

    fn speleo_empty_or_water(&self, pos: [i32; 3]) -> bool {
        self.block_at(pos[0], pos[1], pos[2]).is_some_and(|s| {
            ferrite_data::block_props::get(s).is_air
                || ferrite_data::blocks::state(s).is_some_and(|(n, _)| n == "minecraft:water")
        })
    }

    /// `FluidState.is(FluidTags.WATER)` (also true for waterlogged blocks).
    fn speleo_water_at(&self, pos: [i32; 3]) -> bool {
        self.block_at(pos[0], pos[1], pos[2]).is_some_and(|s| {
            matches!(
                ferrite_data::block_props::get(s).fluid,
                Some((FluidKind::Water | FluidKind::FlowingWater, _, _))
            )
        })
    }

    /// `SpeleothemUtils.placeBaseBlockIfPossible`.
    fn speleo_place_base(&mut self, pos: [i32; 3], b: &SpeleothemBlocks) -> bool {
        let replaceable = self
            .block_at(pos[0], pos[1], pos[2])
            .is_some_and(|s| b.replaceable.get(usize::from(s)).copied().unwrap_or(false));
        if replaceable {
            self.set_world_block(pos[0], pos[1], pos[2], b.base);
        }
        replaceable
    }

    /// `SpeleothemUtils.growSpeleothem`: `tip` is +1 (up) or -1 (down).
    fn speleo_grow(
        &mut self,
        start: [i32; 3],
        tip: i32,
        height: i32,
        merged_tip: bool,
        b: &SpeleothemBlocks,
    ) {
        let base_ok = self
            .block_at(start[0], start[1] - tip, start[2])
            .is_some_and(|s| self.speleo_is_base(s, b));
        if !base_ok {
            return;
        }
        // `buildBaseToTipColumn`: base, middles, frustum, tip.
        let mut thicknesses: Vec<&str> = Vec::new();
        if height >= 3 {
            thicknesses.push("base");
            thicknesses.extend(std::iter::repeat_n("middle", (height - 3) as usize));
        }
        if height >= 2 {
            thicknesses.push("frustum");
        }
        if height >= 1 {
            thicknesses.push(if merged_tip { "tip_merge" } else { "tip" });
        }
        let direction = if tip > 0 { "up" } else { "down" };
        let mut pos = start;
        for thickness in thicknesses {
            let waterlogged = if self.speleo_water_at(pos) {
                "true"
            } else {
                "false"
            };
            let state = ferrite_data::blocks::state_id(
                b.pointed_name,
                &[
                    ("thickness", thickness),
                    ("vertical_direction", direction),
                    ("waterlogged", waterlogged),
                ],
            )
            .unwrap_or(b.pointed);
            self.set_world_block(pos[0], pos[1], pos[2], state);
            pos[1] += tip;
        }
    }

    /// `SpeleothemFeature.place`.
    fn place_speleothem(
        &mut self,
        cfg: &Speleothem,
        random: &mut WorldgenRandom,
        origin: [i32; 3],
    ) {
        let b = &cfg.blocks;
        let base_at = |w: &Self, y: i32| {
            w.block_at(origin[0], y, origin[2])
                .is_some_and(|s| w.speleo_is_base(s, b))
        };
        let (above, below) = (base_at(self, origin[1] + 1), base_at(self, origin[1] - 1));
        let tip = match (above, below) {
            (true, true) => {
                if random.next_bool() {
                    -1
                } else {
                    1
                }
            }
            (true, false) => -1,
            (false, true) => 1,
            (false, false) => return,
        };
        // `createPatchOfBaseBlocks` at the root (the block behind the tip).
        let root = [origin[0], origin[1] - tip, origin[2]];
        self.speleo_place_base(root, b);
        const HORIZONTAL: [[i32; 3]; 4] = [[0, 0, -1], [1, 0, 0], [0, 0, 1], [-1, 0, 0]];
        for step in HORIZONTAL {
            if random.next_f32() > cfg.chance_of_directional_spread {
                continue;
            }
            let pos1 = [root[0] + step[0], root[1], root[2] + step[2]];
            self.speleo_place_base(pos1, b);
            if random.next_f32() > cfg.chance_of_spread_radius2 {
                continue;
            }
            let pos2 = random_direction_step(random, pos1);
            self.speleo_place_base(pos2, b);
            if random.next_f32() > cfg.chance_of_spread_radius3 {
                continue;
            }
            let pos3 = random_direction_step(random, pos2);
            self.speleo_place_base(pos3, b);
        }
        let taller = random.next_f32() < cfg.chance_of_taller_generation
            && self.speleo_empty_or_water([origin[0], origin[1] + tip, origin[2]]);
        self.speleo_grow(origin, tip, if taller { 2 } else { 1 }, false, b);
    }

    /// `Column.scan` with `isEmptyOrWater` inside and "neither empty nor water" edges. Returns
    /// `(floor, ceiling)`.
    fn speleo_scan(&self, pos: [i32; 3], range: i32) -> Option<(Option<i32>, Option<i32>)> {
        if !self.speleo_empty_or_water(pos) {
            return None;
        }
        let edge = |dir: i32| {
            let mut y = pos[1];
            let mut i = 1;
            while i < range && self.speleo_empty_or_water([pos[0], y, pos[2]]) {
                y += dir;
                i += 1;
            }
            let at = [pos[0], y, pos[2]];
            let solid_edge = self
                .block_at(at[0], at[1], at[2])
                .is_some_and(|_| !self.speleo_empty_or_water(at));
            solid_edge.then_some(y)
        };
        Some((edge(-1), edge(1)))
    }

    /// `SpeleothemClusterFeature.canPlacePool`.
    fn speleo_can_place_pool(&self, pos: [i32; 3], b: &SpeleothemBlocks) -> bool {
        let Some(state) = self.block_at(pos[0], pos[1], pos[2]) else {
            return false;
        };
        let name = ferrite_data::blocks::state(state).map_or("", |(n, _)| n);
        if name == "minecraft:water" || name == b.base_name || name == b.pointed_name {
            return false;
        }
        if self.speleo_water_at([pos[0], pos[1] + 1, pos[2]]) {
            return false;
        }
        let adjacent_ok = |p: [i32; 3]| {
            self.block_at(p[0], p[1], p[2]).is_some_and(|s| {
                Self::tag_has("minecraft:base_stone_overworld", s)
                    || matches!(
                        ferrite_data::block_props::get(s).fluid,
                        Some((FluidKind::Water | FluidKind::FlowingWater, _, _))
                    )
            })
        };
        [[0, 0, -1], [1, 0, 0], [0, 0, 1], [-1, 0, 0]]
            .iter()
            .all(|d| adjacent_ok([pos[0] + d[0], pos[1], pos[2] + d[2]]))
            && adjacent_ok([pos[0], pos[1] - 1, pos[2]])
    }

    /// `SpeleothemClusterFeature.replaceBlocksWithBaseBlocks`.
    fn speleo_replace_with_base(
        &mut self,
        first: [i32; 3],
        max_count: i32,
        dir: i32,
        b: &SpeleothemBlocks,
    ) {
        let mut pos = first;
        for _ in 0..max_count {
            if !self.speleo_place_base(pos, b) {
                return;
            }
            pos[1] += dir;
        }
    }

    /// `SpeleothemClusterFeature.getSpeleothemHeight`.
    fn speleo_height(
        cfg: &SpeleothemCluster,
        random: &mut WorldgenRandom,
        dx: i32,
        dz: i32,
        density: f32,
        max_height: i32,
    ) -> i32 {
        if random.next_f32() > density {
            return 0;
        }
        let distance = f64::from(dx.abs() + dz.abs());
        let t = distance / f64::from(cfg.max_distance_from_center_height_bias);
        let from = f64::from(max_height) / 2.0;
        let mean = if t < 0.0 {
            from
        } else if t > 1.0 {
            0.0
        } else {
            from + t * (0.0 - from)
        } as f32;
        clamped_normal(
            random,
            mean,
            cfg.height_deviation as f32,
            0.0,
            max_height as f32,
        ) as i32
    }

    /// `SpeleothemClusterFeature.place`: `dripstone_cluster` and `sulfur_spike_cluster`.
    fn place_speleothem_cluster(
        &mut self,
        cfg: &SpeleothemCluster,
        random: &mut WorldgenRandom,
        origin: [i32; 3],
    ) {
        if !self.speleo_empty_or_water(origin) {
            return;
        }
        let height = cfg.height.sample(random);
        let wetness = cfg.wetness.sample(random);
        let density = cfg.density.sample(random);
        let x_radius = cfg.radius.sample(random);
        let z_radius = cfg.radius.sample(random);
        for dx in -x_radius..=x_radius {
            for dz in -z_radius..=z_radius {
                // `getChanceOfStalagmiteOrStalactite`: `Mth.clampedMap` in `float`.
                let distance_from_edge = (x_radius - dx.abs()).min(z_radius - dz.abs());
                let t = distance_from_edge as f32 / cfg.max_distance_from_edge as f32;
                let chance = if t < 0.0 {
                    cfg.chance_at_max_dist
                } else if t > 1.0 {
                    1.0
                } else {
                    cfg.chance_at_max_dist + t * (1.0 - cfg.chance_at_max_dist)
                };
                let pos = [origin[0] + dx, origin[1], origin[2] + dz];
                self.place_speleothem_column(
                    cfg,
                    random,
                    pos,
                    [dx, dz],
                    wetness,
                    f64::from(chance),
                    height,
                    density,
                );
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn place_speleothem_column(
        &mut self,
        cfg: &SpeleothemCluster,
        random: &mut WorldgenRandom,
        pos: [i32; 3],
        [dx, dz]: [i32; 2],
        chance_of_water: f32,
        chance_of_speleothem: f64,
        cluster_height: i32,
        density: f32,
    ) {
        let b = &cfg.blocks;
        let Some((base_floor, ceiling)) = self.speleo_scan(pos, cfg.floor_to_ceiling_search_range)
        else {
            return;
        };
        if ceiling.is_none() && base_floor.is_none() {
            return;
        }
        let at = |y: i32| [pos[0], y, pos[2]];
        let want_pool = random.next_f32() < chance_of_water;
        let mut floor = base_floor;
        if want_pool
            && let Some(fy) = base_floor
            && self.speleo_can_place_pool(at(fy), b)
        {
            floor = Some(fy - 1);
            let water = ferrite_data::blocks::default_state("minecraft:water").unwrap_or(0);
            self.set_world_block(pos[0], fy, pos[2], water);
        }
        let column_height = match (floor, ceiling) {
            (Some(f), Some(c)) => Some(c - f - 1),
            _ => None,
        };
        let is_lava = |w: &Self, y: i32| w.name_at(pos[0], y, pos[2]) == Some("minecraft:lava");
        let want_stalactite = random.next_f64() < chance_of_speleothem;
        let mut stalactite_height = 0;
        if let Some(cy) = ceiling
            && want_stalactite
            && !is_lava(self, cy)
        {
            let thickness = cfg.layer_thickness.sample(random);
            self.speleo_replace_with_base(at(cy), thickness, 1, b);
            let max_for_column = match floor {
                Some(f) => cluster_height.min(cy - f),
                None => cluster_height,
            };
            stalactite_height = Self::speleo_height(cfg, random, dx, dz, density, max_for_column);
        }
        let want_stalagmite = random.next_f64() < chance_of_speleothem;
        let mut stalagmite_height = 0;
        if let Some(fy) = floor
            && want_stalagmite
            && !is_lava(self, fy)
        {
            let thickness = cfg.layer_thickness.sample(random);
            self.speleo_replace_with_base(at(fy), thickness, -1, b);
            stalagmite_height = if ceiling.is_some() {
                let diff = cfg.max_stalagmite_stalactite_height_diff;
                let jitter = random.next_i32_bound(diff * 2 + 1) - diff;
                (stalactite_height + jitter).max(0)
            } else {
                Self::speleo_height(cfg, random, dx, dz, density, cluster_height)
            };
        }
        let (actual_stalactite, actual_stalagmite) = match (ceiling, floor) {
            (Some(cy), Some(fy)) if cy - stalactite_height <= fy + stalagmite_height => {
                let lowest_bottom = (cy - stalactite_height).max(fy + 1);
                let highest_top = (fy + stalagmite_height).min(cy - 1);
                let bottom =
                    random.next_i32_bound(highest_top + 1 - lowest_bottom + 1) + lowest_bottom;
                (cy - bottom, bottom - 1 - fy)
            }
            _ => (stalactite_height, stalagmite_height),
        };
        let merge_tips = random.next_bool()
            && actual_stalactite > 0
            && actual_stalagmite > 0
            && column_height == Some(actual_stalactite + actual_stalagmite);
        if let Some(cy) = ceiling {
            self.speleo_grow(at(cy - 1), -1, actual_stalactite, merge_tips, b);
        }
        if let Some(fy) = floor {
            self.speleo_grow(at(fy + 1), 1, actual_stalagmite, merge_tips, b);
        }
    }

    /// `LargeDripstoneFeature.place`: large dripstone stalactites/stalagmites.
    fn place_large_dripstone(&mut self, random: &mut WorldgenRandom, origin: [i32; 3]) {
        let drip = ferrite_data::blocks::default_state("minecraft:dripstone_block").unwrap_or(0);
        if drip == 0 {
            return;
        }
        let rad = (random.next_i32_bound(17) + 3).min(6);
        let h = random.next_i32_bound(10) + 4;
        for dy in 0..h {
            let r = ((1.0 - dy as f32 / h as f32) * rad as f32).ceil() as i32;
            for dx in -r..=r {
                for dz in -r..=r {
                    if dx * dx + dz * dz <= r * r
                        && self
                            .block_at(origin[0] + dx, origin[1] + dy, origin[2] + dz)
                            .is_some_and(|s| ferrite_data::block_props::get(s).is_air)
                        && let Some(at) = self.index(origin[0] + dx, origin[1] + dy, origin[2] + dz)
                    {
                        self.blocks[at] = drip;
                    }
                }
            }
        }
    }

    /// `RootSystemFeature.place`: `rooted_azalea_tree` and `rooted_sulfur_spring`.
    fn place_root_system(
        &mut self,
        cfg: &RootSystem,
        biomes: Option<&HashSet<String>>,
        random: &mut WorldgenRandom,
        origin: [i32; 3],
    ) {
        // Search upward for tree placement position (matches vanilla `RootSystemFeature`)
        let is_solid = |w: &Self, x: i32, y: i32, z: i32| {
            w.block_at(x, y, z)
                .is_some_and(|s| !ferrite_data::block_props::get(s).is_air && !is_fluid_state(s))
        };
        let mut tree_y = None;
        for dy in 1..cfg.root_column_max_height {
            let y = origin[1] + dy;
            if y >= self.min_y + self.depth - cfg.required_vertical_space_for_tree {
                break;
            }
            if !self.test(&cfg.allowed_tree_position, [origin[0], y, origin[2]]) {
                continue;
            }
            if !is_solid(self, origin[0], y - 1, origin[2]) {
                continue;
            }
            let space_ok = (1..=cfg.required_vertical_space_for_tree).all(|k| {
                self.block_at(origin[0], y + k, origin[2])
                    .is_some_and(|s| ferrite_data::block_props::get(s).is_air)
            });
            if !space_ok {
                continue;
            }
            if cfg.level_test_distance > 0 {
                let d = cfg.level_test_distance;
                let dev = cfg.max_level_deviation;
                let level_ok = [[-d, 0], [d, 0], [0, -d], [0, d]].iter().all(|off| {
                    let (wx, wz) = (origin[0] + off[0], origin[2] + off[1]);
                    is_solid(self, wx, y - dev, wz)
                        && self
                            .block_at(wx, y + dev, wz)
                            .is_some_and(|s| ferrite_data::block_props::get(s).is_air)
                });
                if !level_ok {
                    continue;
                }
            }
            tree_y = Some(y);
            break;
        }
        let Some(ty) = tree_y else {
            return;
        };
        // Place tree/feature at surface
        self.run_modifiers(
            &cfg.feature.modifiers,
            &cfg.feature.kind,
            biomes,
            random,
            0,
            [origin[0], ty, origin[2]],
        );
        // Place rooted dirt column from origin.y up to ty
        for y in origin[1]..ty {
            for _ in 0..cfg.root_placement_attempts {
                let wx =
                    origin[0] + random.next_i32_bound(cfg.root_radius * 2 + 1) - cfg.root_radius;
                let wz =
                    origin[2] + random.next_i32_bound(cfg.root_radius * 2 + 1) - cfg.root_radius;
                if let Some(st) = self.block_at(wx, y, wz)
                    && Self::tag_has("minecraft:azalea_root_replaceable", st)
                {
                    let root = self.sample_provider(&cfg.root_state_provider, random, [wx, y, wz]);
                    if let Some(at) = self.index(wx, y, wz) {
                        self.blocks[at] = root;
                    }
                }
            }
        }
        // Hanging roots below origin
        for _ in 0..cfg.hanging_root_placement_attempts {
            let wx = origin[0] + random.next_i32_bound(cfg.hanging_root_radius * 2 + 1)
                - cfg.hanging_root_radius;
            let wy = origin[1] - random.next_i32_bound(cfg.hanging_roots_vertical_span.max(1));
            let wz = origin[2] + random.next_i32_bound(cfg.hanging_root_radius * 2 + 1)
                - cfg.hanging_root_radius;
            if self
                .block_at(wx, wy, wz)
                .is_some_and(|s| ferrite_data::block_props::get(s).is_air)
                && self
                    .block_at(wx, wy + 1, wz)
                    .is_some_and(|s| ferrite_data::block_props::get(s).can_occlude)
            {
                let hst =
                    self.sample_provider(&cfg.hanging_root_state_provider, random, [wx, wy, wz]);
                if let Some(at) = self.index(wx, wy, wz) {
                    self.blocks[at] = hst;
                }
            }
        }
    }

    /// `ReplaceBlobsFeature.place`: `basalt_blobs` and `blackstone_blobs` in Nether.
    fn place_replace_blobs(
        &mut self,
        cfg: &ReplaceBlobs,
        random: &mut WorldgenRandom,
        mut origin: [i32; 3],
    ) {
        // Find target downward
        let mut found = false;
        while origin[1] > self.min_y + 1 {
            if self.block_at(origin[0], origin[1], origin[2]) == Some(cfg.target) {
                found = true;
                break;
            }
            origin[1] -= 1;
        }
        if !found {
            return;
        }
        let rx = cfg.radius.sample(random);
        let ry = cfg.radius.sample(random);
        let rz = cfg.radius.sample(random);
        let max_r = rx.max(ry).max(rz);
        for dx in -rx..=rx {
            for dy in -ry..=ry {
                for dz in -rz..=rz {
                    if dx.abs() + dy.abs() + dz.abs() > max_r {
                        continue;
                    }
                    let (wx, wy, wz) = (origin[0] + dx, origin[1] + dy, origin[2] + dz);
                    if self.block_at(wx, wy, wz) == Some(cfg.target) {
                        self.set_world_block(wx, wy, wz, cfg.state);
                    }
                }
            }
        }
    }

    /// `RandomNeighborSpreadFeature.place`: `glowstone`, `glowstone_extra`, `weeping_vines`.
    fn place_random_neighbor_spread(
        &mut self,
        cfg: &RandomNeighborSpread,
        random: &mut WorldgenRandom,
        origin: [i32; 3],
    ) {
        const DIRS: [[i32; 3]; 6] = [
            [0, -1, 0],
            [0, 1, 0],
            [0, 0, -1],
            [0, 0, 1],
            [-1, 0, 0],
            [1, 0, 0],
        ];
        let first = self.sample_provider(&cfg.block, random, origin);
        self.set_world_block(origin[0], origin[1], origin[2], first);
        let attempts = cfg.attempts.sample(random);
        for _ in 0..attempts {
            let dx = cfg.xz_offset.sample(random);
            let dy = cfg.y_offset.sample(random);
            let dz = cfg.xz_offset.sample(random);
            let p = [origin[0] + dx, origin[1] + dy, origin[2] + dz];
            if !self.test(&cfg.can_replace, p) {
                continue;
            }
            let mut adj = 0;
            for d in DIRS {
                if self
                    .name_at(p[0] + d[0], p[1] + d[1], p[2] + d[2])
                    .is_some_and(|name| cfg.accepted_neighbors.contains(name))
                {
                    adj += 1;
                }
                if adj > 1 {
                    break;
                }
            }
            if adj == 1 {
                let st = self.sample_provider(&cfg.block, random, p);
                self.set_world_block(p[0], p[1], p[2], st);
            }
        }
    }

    /// `DeltaFeature.place` (26.3): walks `BlockPos.withinManhattan(origin, sizeX, 0, sizeZ)` in
    /// vanilla's order and stops at the first cell beyond `max(sizeX, sizeZ)`. Every clear cell
    /// gets the rim block, and the cell offset by the rim sizes gets the contents when clear.
    fn place_delta(
        &mut self,
        cfg: &DeltaFeatureCfg,
        random: &mut WorldgenRandom,
        origin: [i32; 3],
    ) {
        let spawn_rim = random.next_f64() < 0.9;
        let rim_x = if spawn_rim {
            cfg.rim_size.sample(random)
        } else {
            0
        };
        let rim_z = if spawn_rim {
            cfg.rim_size.sample(random)
        } else {
            0
        };
        let has_rim = spawn_rim && rim_x != 0 && rim_z != 0;
        let radius_x = cfg.size.sample(random);
        let radius_z = cfg.size.sample(random);
        let limit = radius_x.max(radius_z);
        for [dx, dz] in manhattan_offsets(radius_x, radius_z) {
            if dx.abs() + dz.abs() > limit {
                break;
            }
            let (wx, wy, wz) = (origin[0] + dx, origin[1], origin[2] + dz);
            if !self.delta_clear(wx, wy, wz, cfg.contents) {
                continue;
            }
            if has_rim {
                self.set_world_block(wx, wy, wz, cfg.rim);
            }
            let (ox, oz) = (wx + rim_x, wz + rim_z);
            if self.delta_clear(ox, wy, oz, cfg.contents) {
                self.set_world_block(ox, wy, oz, cfg.contents);
            }
        }
    }

    /// `DeltaFeature.isClear`: not the contents block, not one of the structure blocks the delta
    /// must keep, solid below and on its four sides, and air above.
    fn delta_clear(&self, x: i32, y: i32, z: i32, contents: u16) -> bool {
        let Some(cur) = self.block_at(x, y, z) else {
            return false;
        };
        let name = |s: u16| ferrite_data::blocks::state(s).map(|(n, _)| n);
        if name(cur) == name(contents) {
            return false;
        }
        if matches!(
            name(cur),
            Some(
                "minecraft:bedrock"
                    | "minecraft:nether_bricks"
                    | "minecraft:nether_brick_fence"
                    | "minecraft:nether_brick_stairs"
                    | "minecraft:nether_wart"
                    | "minecraft:chest"
                    | "minecraft:spawner"
            )
        ) {
            return false;
        }
        const DIRS: [[i32; 3]; 6] = [
            [0, -1, 0],
            [0, 1, 0],
            [0, 0, -1],
            [0, 0, 1],
            [-1, 0, 0],
            [1, 0, 0],
        ];
        DIRS.iter().all(|d| {
            let air = self
                .block_at(x + d[0], y + d[1], z + d[2])
                .is_some_and(|s| ferrite_data::block_props::get(s).is_air);
            air == (d[1] == 1)
        })
    }

    /// `HugeFungusFeature.place` (exact 26.3: the stem loops `-r..=r`, the hat draws a random
    /// radius per layer and the decor/hat/vine draws in vanilla's order).
    fn place_huge_fungus(
        &mut self,
        cfg: &HugeFungus,
        random: &mut WorldgenRandom,
        origin: [i32; 3],
    ) {
        if self.block_at(origin[0], origin[1] - 1, origin[2]) != Some(cfg.valid_base_block) {
            return;
        }
        let mut height = between(random, 4, 13);
        if random.next_i32_bound(12) == 0 {
            height *= 2;
        }
        if !cfg.planted && origin[1] + height + 1 >= self.min_y + self.depth {
            return;
        }
        let huge = !cfg.planted && random.next_f32() < 0.06;
        let air = ferrite_data::blocks::default_state("minecraft:air").unwrap_or(0);
        self.set_world_block(origin[0], origin[1], origin[2], air);
        self.place_fungus_stem(cfg, random, origin, height, huge);
        self.place_fungus_hat(cfg, random, origin, height, huge);
    }

    /// `HugeFungusFeature.isReplaceable`.
    fn fungus_replaceable(&self, cfg: &HugeFungus, pos: [i32; 3], plants: bool) -> bool {
        self.block_at(pos[0], pos[1], pos[2])
            .is_some_and(|s| ferrite_data::block_props::get(s).replaceable)
            || (plants && self.test(&cfg.replaceable_blocks, pos))
    }

    fn place_fungus_stem(
        &mut self,
        cfg: &HugeFungus,
        random: &mut WorldgenRandom,
        origin: [i32; 3],
        height: i32,
        huge: bool,
    ) {
        let radius = i32::from(huge);
        for dx in -radius..=radius {
            for dz in -radius..=radius {
                let corner = huge && dx.abs() == radius && dz.abs() == radius;
                for dy in 0..height {
                    let p = [origin[0] + dx, origin[1] + dy, origin[2] + dz];
                    if !self.fungus_replaceable(cfg, p, true) {
                        continue;
                    }
                    if cfg.planted || !corner || random.next_f32() < 0.1 {
                        self.set_world_block(p[0], p[1], p[2], cfg.stem_state);
                    }
                }
            }
        }
    }

    fn place_fungus_hat(
        &mut self,
        cfg: &HugeFungus,
        random: &mut WorldgenRandom,
        origin: [i32; 3],
        height: i32,
        huge: bool,
    ) {
        let vines = ferrite_data::blocks::state(cfg.hat_state)
            .is_some_and(|(name, _)| name == "minecraft:nether_wart_block");
        let chance = |p: f32| if vines { p } else { 0.0 };
        let hat_height = (random.next_i32_bound(1 + height / 3) + 5).min(height);
        let hat_start = height - hat_height;
        for dy in hat_start..=height {
            let mut radius = if dy < height - random.next_i32_bound(3) {
                2
            } else {
                1
            };
            if hat_height > 8 && dy < hat_start + 4 {
                radius = 3;
            }
            if huge {
                radius += 1;
            }
            for dx in -radius..=radius {
                for dz in -radius..=radius {
                    let edge_x = dx == -radius || dx == radius;
                    let edge_z = dz == -radius || dz == radius;
                    let inside = !edge_x && !edge_z && dy != height;
                    let corner = edge_x && edge_z;
                    let p = [origin[0] + dx, origin[1] + dy, origin[2] + dz];
                    if !self.fungus_replaceable(cfg, p, false) {
                        continue;
                    }
                    if dy < hat_start + 3 {
                        if !inside {
                            self.fungus_hat_drop(cfg, random, p, vines);
                        }
                    } else if inside {
                        self.fungus_hat_block(cfg, random, p, [0.1, 0.2, chance(0.1)]);
                    } else if corner {
                        self.fungus_hat_block(cfg, random, p, [0.01, 0.7, chance(0.083)]);
                    } else {
                        self.fungus_hat_block(cfg, random, p, [5.0e-4, 0.98, chance(0.07)]);
                    }
                }
            }
        }
    }

    /// `HugeFungusFeature.placeHatBlock`; `odds` is `[decor, hat, vines]`.
    fn fungus_hat_block(
        &mut self,
        cfg: &HugeFungus,
        random: &mut WorldgenRandom,
        p: [i32; 3],
        odds: [f32; 3],
    ) {
        if random.next_f32() < odds[0] {
            self.set_world_block(p[0], p[1], p[2], cfg.decor_state);
        } else if random.next_f32() < odds[1] {
            self.set_world_block(p[0], p[1], p[2], cfg.hat_state);
            if random.next_f32() < odds[2] {
                self.try_place_weeping_vines(random, p);
            }
        }
    }

    /// `HugeFungusFeature.placeHatDropBlock`.
    fn fungus_hat_drop(
        &mut self,
        cfg: &HugeFungus,
        random: &mut WorldgenRandom,
        p: [i32; 3],
        vines: bool,
    ) {
        if self.block_at(p[0], p[1] - 1, p[2]) == Some(cfg.hat_state) {
            self.set_world_block(p[0], p[1], p[2], cfg.hat_state);
        } else if f64::from(random.next_f32()) < 0.15 {
            self.set_world_block(p[0], p[1], p[2], cfg.hat_state);
            if vines && random.next_i32_bound(11) == 0 {
                self.try_place_weeping_vines(random, p);
            }
        }
    }

    /// `HugeFungusFeature.tryPlaceWeepingVines` and `placeWeepingVinesColumn` (ages 23..=25).
    fn try_place_weeping_vines(&mut self, random: &mut WorldgenRandom, hat: [i32; 3]) {
        let mut at = [hat[0], hat[1] - 1, hat[2]];
        if !self.is_air(at[0], at[1], at[2]) {
            return;
        }
        let mut goal = between(random, 1, 5);
        if random.next_i32_bound(7) == 0 {
            goal *= 2;
        }
        let (Some(head), Some(plant)) = (
            ferrite_data::blocks::default_state("minecraft:weeping_vines"),
            ferrite_data::blocks::default_state("minecraft:weeping_vines_plant"),
        ) else {
            return;
        };
        for height in 0..=goal {
            if self.is_air(at[0], at[1], at[2]) {
                if height == goal || !self.is_air(at[0], at[1] - 1, at[2]) {
                    let age = between(random, 23, 25).to_string();
                    let state = set_property(head, "age", &age);
                    self.set_world_block(at[0], at[1], at[2], state);
                    break;
                }
                self.set_world_block(at[0], at[1], at[2], plant);
            }
            at[1] -= 1;
        }
    }

    /// `SingleBlockPillarFeature.place`: `basalt_pillar` vertical columns (exact 26.3 bytecode:
    /// moves in `direction` while `can_replace && random.nextFloat() < chance_to_continue`, then
    /// runs `cap_feature` at the last placed block).
    fn place_single_block_pillar(
        &mut self,
        cfg: &SingleBlockPillar,
        biomes: Option<&HashSet<String>>,
        random: &mut WorldgenRandom,
        origin: [i32; 3],
    ) {
        let mut cursor = origin;
        let max_y = self.min_y + self.depth;
        while self.test(&cfg.can_replace, cursor)
            && random.next_f32() < cfg.chance_to_continue
            && cursor[1] >= self.min_y
            && cursor[1] < max_y
        {
            let st = self.sample_provider(&cfg.block, random, cursor);
            self.set_world_block(cursor[0], cursor[1], cursor[2], st);
            cursor[1] += cfg.direction;
        }
        cursor[1] -= cfg.direction;
        if let Some(cap) = &cfg.cap_feature {
            self.run_modifiers(&cap.modifiers, &cap.kind, biomes, random, 0, cursor);
        }
    }

    /// `ProjectedRandomPatchySquare.place`: exact 26.3 bytecode (`-r..=r`,
    /// `nextInt(r*r+1) < (r*r+1) - |dx|*|dz|`, project down while `project_through(p.below())`,
    /// then evaluate `rule_predicate` at `p`).
    fn place_projected_patchy_square(
        &mut self,
        cfg: &ProjectedPatchySquare,
        random: &mut WorldgenRandom,
        origin: [i32; 3],
    ) {
        let r = cfg.size.sample(random);
        let bound = r * r + 1;
        for dx in -r..=r {
            for dz in -r..=r {
                let prod = dx.abs() * dz.abs();
                if random.next_i32_bound(bound) >= bound - prod {
                    continue;
                }
                let mut p = [origin[0] + dx, origin[1], origin[2] + dz];
                let mut steps = cfg.max_projection_height;
                while self.test(&cfg.project_through, [p[0], p[1] - 1, p[2]]) {
                    p[1] -= 1;
                    steps -= 1;
                    if steps <= 0 {
                        break;
                    }
                }
                if let Some(pred) = &cfg.rule_predicate
                    && !self.test(pred, p)
                {
                    continue;
                }
                let st = self.sample_provider(&cfg.block, random, p);
                self.set_world_block(p[0], p[1], p[2], st);
            }
        }
    }

    /// `FossilFeature.place`: underground bone/coal/diamond fossil templates.
    fn place_fossil(&mut self, cfg: &FossilCfg, random: &mut WorldgenRandom, origin: [i32; 3]) {
        use crate::game::structure_template::{Mirror, Rotation, Template};
        if cfg.fossil_structures.is_empty() {
            return;
        }
        let rot = Rotation::from_steps(random.next_i32_bound(4) as u8);
        let idx = random.next_i32_bound(cfg.fossil_structures.len() as i32) as usize;
        let Some(fossil_tpl) = Template::load(&cfg.fossil_structures[idx]) else {
            return;
        };
        let overlay_tpl = cfg
            .overlay_structures
            .get(idx)
            .and_then(|id| Template::load(id));
        let [sx, _sy, sz] = fossil_tpl.size;
        let (rx, rz) = match rot {
            Rotation::None | Rotation::Clockwise180 => (sx, sz),
            Rotation::Clockwise90 | Rotation::CounterClockwise90 => (sz, sx),
        };
        let base_x = origin[0] - rx / 2;
        let base_z = origin[2] - rz / 2;
        let mut min_surface = origin[1];
        for dx in 0..rx {
            for dz in 0..rz {
                min_surface = min_surface.min(self.heightmap_at(
                    HeightmapKind::OceanFloorWg,
                    base_x + dx,
                    base_z + dz,
                ));
            }
        }
        let place_y = (min_surface - 15 - random.next_i32_bound(10)).max(self.min_y + 10);
        let origin = [base_x, place_y, base_z];
        let corners = [
            [origin[0], origin[1], origin[2]],
            [origin[0] + rx - 1, origin[1], origin[2]],
            [origin[0], origin[1], origin[2] + rz - 1],
            [origin[0] + rx - 1, origin[1], origin[2] + rz - 1],
        ];
        let empty_corners = corners
            .iter()
            .filter(|c| {
                self.block_at(c[0], c[1], c[2])
                    .is_none_or(|s| ferrite_data::block_props::get(s).is_air)
            })
            .count() as i32;
        if empty_corners > cfg.max_empty_corners_allowed {
            return;
        }
        let cannot_replace = |s: u16| Self::tag_has("minecraft:features_cannot_replace", s);
        for (rel, st) in fossil_tpl
            .place_with_entities(rot, Mirror::None, 0.9, self.seed)
            .0
        {
            if ferrite_data::block_props::get(st).is_air {
                continue;
            }
            let (wx, wy, wz) = (origin[0] + rel[0], origin[1] + rel[1], origin[2] + rel[2]);
            if let Some(at) = self.index(wx, wy, wz)
                && !cannot_replace(self.blocks[at])
            {
                self.blocks[at] = st;
            }
        }
        if let Some(ov) = overlay_tpl {
            for (rel, st) in ov.place_with_entities(rot, Mirror::None, 0.1, self.seed).0 {
                if ferrite_data::block_props::get(st).is_air {
                    continue;
                }
                let (wx, wy, wz) = (origin[0] + rel[0], origin[1] + rel[1], origin[2] + rel[2]);
                if let Some(at) = self.index(wx, wy, wz)
                    && !cannot_replace(self.blocks[at])
                {
                    self.blocks[at] = st;
                }
            }
        }
    }

    /// `TemplateFeature.place`: places a weighted NBT structure template (e.g. `desert_well`).
    fn place_template(
        &mut self,
        cfg: &TemplateFeatureCfg,
        random: &mut WorldgenRandom,
        origin: [i32; 3],
    ) {
        use crate::game::structure_template::{Mirror, Rotation, Template};
        let total: i32 = cfg.templates.iter().map(|(w, _)| *w).sum();
        if total <= 0 {
            return;
        }
        let mut pick = random.next_i32_bound(total);
        let mut chosen = &cfg.templates[0].1;
        for (w, id) in &cfg.templates {
            pick -= *w;
            if pick < 0 {
                chosen = id;
                break;
            }
        }
        let Some(tpl) = Template::load(chosen) else {
            return;
        };
        for (rel, st) in tpl
            .place_with_entities(Rotation::None, Mirror::None, 1.0, self.seed)
            .0
        {
            let (wx, wy, wz) = (origin[0] + rel[0], origin[1] + rel[1], origin[2] + rel[2]);
            if let Some(at) = self.index(wx, wy, wz) {
                self.blocks[at] = st;
            }
        }
    }

    /// `EndSpikeFeature.place`: the 10 vanilla End obsidian pillars around `(0, 0)` (radius 42,
    /// deterministic shuffled heights/radii from world seed, iron bars cages on guarded pillars).
    fn place_end_spike(&mut self, origin: [i32; 3]) {
        use ferrite_worldgen::random::LegacyRandom;
        let obsidian = ferrite_data::blocks::default_state("minecraft:obsidian").unwrap_or(0);
        let bedrock = ferrite_data::blocks::default_state("minecraft:bedrock").unwrap_or(0);
        let iron_bars = ferrite_data::blocks::default_state("minecraft:iron_bars").unwrap_or(0);
        let air = ferrite_data::blocks::default_state("minecraft:air").unwrap_or(0);
        if obsidian == 0 {
            return;
        }
        let mut seed_rng = LegacyRandom::new(self.seed);
        let spike_seed = (seed_rng.next_long() as u64) & 0xFFFF;
        let mut shuffle_rng = LegacyRandom::new(spike_seed);
        let mut sizes: [i32; 10] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9];
        for i in (1..10).rev() {
            let j = shuffle_rng.next_int_bounded((i + 1) as i32) as usize;
            sizes.swap(i, j);
        }
        let chunk_x = origin[0].div_euclid(16);
        let chunk_z = origin[2].div_euclid(16);
        for (i, &s) in sizes.iter().enumerate() {
            let angle = 2.0 * (-std::f64::consts::PI + (std::f64::consts::PI / 10.0) * i as f64);
            let cx = (42.0 * angle.cos()).floor() as i32;
            let cz = (42.0 * angle.sin()).floor() as i32;
            if cx.div_euclid(16) != chunk_x || cz.div_euclid(16) != chunk_z {
                continue;
            }
            let rad = 2 + s / 3;
            let height = 76 + s * 3;
            let guarded = s == 1 || s == 2;
            let r_sq = rad * rad + 1;
            for wx in cx - rad..=cx + rad {
                for wz in cz - rad..=cz + rad {
                    let dx = wx - cx;
                    let dz = wz - cz;
                    if dx * dx + dz * dz <= r_sq {
                        for wy in self.min_y..height {
                            if let Some(at) = self.index(wx, wy, wz) {
                                self.blocks[at] = obsidian;
                            }
                        }
                        for wy in height..height + 10 {
                            if let Some(at) = self.index(wx, wy, wz) {
                                self.blocks[at] = air;
                            }
                        }
                    }
                }
            }
            if guarded && iron_bars != 0 {
                for dx in -2..=2i32 {
                    for dz in -2..=2i32 {
                        for dy in 0..=3i32 {
                            let edge_x = dx.abs() == 2;
                            let edge_z = dz.abs() == 2;
                            let top = dy == 3;
                            if (edge_x || edge_z || top)
                                && let Some(at) = self.index(cx + dx, height + dy, cz + dz)
                            {
                                self.blocks[at] = iron_bars;
                            }
                        }
                    }
                }
            }
            if let Some(at) = self.index(cx, height, cz) {
                self.blocks[at] = bedrock;
            }
        }
    }

    /// `EndIslandFeature.place`: small outer End floating islands (step 0).
    fn place_end_island(&mut self, random: &mut WorldgenRandom, origin: [i32; 3]) {
        let end_stone = ferrite_data::blocks::default_state("minecraft:end_stone").unwrap_or(0);
        if end_stone == 0 {
            return;
        }
        let mut rad = random.next_i32_bound(3) as f32 + 4.0;
        let mut dy = 0;
        while rad > 0.5 {
            let lo = (-rad).floor() as i32;
            let hi = rad.ceil() as i32;
            for dx in lo..=hi {
                for dz in lo..=hi {
                    if (dx * dx + dz * dz) as f32 <= (rad + 1.0) * (rad + 1.0)
                        && let Some(at) = self.index(origin[0] + dx, origin[1] + dy, origin[2] + dz)
                    {
                        self.blocks[at] = end_stone;
                    }
                }
            }
            rad -= random.next_i32_bound(2) as f32 + 0.5;
            dy -= 1;
        }
    }

    /// `EndGatewayFeature.place`: return gateway on outer End islands.
    fn place_end_gateway(&mut self, origin: [i32; 3]) {
        let bedrock = ferrite_data::blocks::default_state("minecraft:bedrock").unwrap_or(0);
        let gateway = ferrite_data::blocks::default_state("minecraft:end_gateway").unwrap_or(0);
        let air = ferrite_data::blocks::default_state("minecraft:air").unwrap_or(0);
        for dx in -1..=1 {
            for dy in -2..=2 {
                for dz in -1..=1 {
                    let (wx, wy, wz) = (origin[0] + dx, origin[1] + dy, origin[2] + dz);
                    let st = if dx == 0 && dy == 0 && dz == 0 {
                        gateway
                    } else if dy == 0 {
                        air
                    } else if (dx == 0 && dz == 0) || (dy.abs() == 1 && (dx == 0 || dz == 0)) {
                        bedrock
                    } else {
                        continue;
                    };
                    if let Some(at) = self.index(wx, wy, wz) {
                        self.blocks[at] = st;
                    }
                }
            }
        }
    }

    /// `ChorusPlantFeature.place`: chorus plants on outer End `end_stone`.
    fn place_chorus_plant(&mut self, random: &mut WorldgenRandom, origin: [i32; 3]) {
        let end_stone = ferrite_data::blocks::default_state("minecraft:end_stone").unwrap_or(0);
        let plant = ferrite_data::blocks::default_state("minecraft:chorus_plant").unwrap_or(0);
        let flower = ferrite_data::blocks::default_state("minecraft:chorus_flower").unwrap_or(0);
        if self.block_at(origin[0], origin[1] - 1, origin[2]) != Some(end_stone)
            || !self
                .block_at(origin[0], origin[1], origin[2])
                .is_some_and(|s| ferrite_data::block_props::get(s).is_air)
        {
            return;
        }
        let h = random.next_i32_bound(4) + 1;
        for dy in 0..h {
            if let Some(at) = self.index(origin[0], origin[1] + dy, origin[2]) {
                self.blocks[at] = plant;
            }
        }
        if let Some(at) = self.index(origin[0], origin[1] + h, origin[2]) {
            self.blocks[at] = flower;
        }
    }

    /// `EndPlatformFeature.place`: 5×5 obsidian spawn platform at (100, 48, 0) with 3 air layers above.
    fn place_end_platform(&mut self, origin: [i32; 3]) {
        let obsidian = ferrite_data::blocks::default_state("minecraft:obsidian").unwrap_or(0);
        let air = ferrite_data::blocks::default_state("minecraft:air").unwrap_or(0);
        for dz in -2..=2 {
            for dx in -2..=2 {
                for dy in -1..3 {
                    let st = if dy == -1 { obsidian } else { air };
                    if let Some(at) = self.index(origin[0] + dx, origin[1] + dy, origin[2] + dz) {
                        self.blocks[at] = st;
                    }
                }
            }
        }
    }

    fn tree_valid_pos(&self, p: [i32; 3]) -> bool {
        let Some(state) = self.block_at(p[0], p[1], p[2]) else {
            return false;
        };
        ferrite_data::block_props::get(state).is_air
            || Self::tag_has("minecraft:replaceable_by_trees", state)
    }

    fn tree_is_free(&self, p: [i32; 3]) -> bool {
        let Some(state) = self.block_at(p[0], p[1], p[2]) else {
            return false;
        };
        ferrite_data::block_props::get(state).is_air
            || Self::tag_has("minecraft:replaceable_by_trees", state)
            || Self::tag_has("minecraft:logs", state)
    }

    fn tree_place_below(&mut self, tree: &Tree, random: &mut WorldgenRandom, p: [i32; 3]) {
        if let Some(prov) = &tree.below_trunk_provider
            && let Some(state) = self.sample_provider_opt(prov, random, p)
        {
            self.set_world_block(p[0], p[1], p[2], state);
        }
    }

    fn tree_place_log(&mut self, tree: &Tree, random: &mut WorldgenRandom, p: [i32; 3]) -> bool {
        if !self.tree_valid_pos(p) {
            return false;
        }
        let state = self.sample_provider(&tree.trunk_provider, random, p);
        self.set_world_block(p[0], p[1], p[2], state);
        true
    }

    fn tree_place_log_axis(
        &mut self,
        tree: &Tree,
        random: &mut WorldgenRandom,
        p: [i32; 3],
        axis: &str,
    ) -> bool {
        if !self.tree_valid_pos(p) {
            return false;
        }
        let state = set_property(
            self.sample_provider(&tree.trunk_provider, random, p),
            "axis",
            axis,
        );
        self.set_world_block(p[0], p[1], p[2], state);
        true
    }

    fn tree_place_leaf(&mut self, tree: &Tree, random: &mut WorldgenRandom, p: [i32; 3]) {
        if !self.tree_valid_pos(p) {
            return;
        }
        let mut state = self.sample_provider(&tree.foliage_provider, random, p);
        // Vanilla `TreeFeature.updateLeaves` sets leaf distance (1..=6) after placing logs so
        // generated trees do not decay on random ticks. Vanilla's JSON `foliage_provider` defaults
        // to `distance=7, persistent=false`, which otherwise causes freshly generated canopies to
        // decay into sparse fragments.
        if ferrite_data::blocks::state(state).is_some_and(|(name, props)| {
            name.ends_with("_leaves") && props.contains(&("distance", "7"))
        }) {
            state = set_property(state, "distance", "1");
        }
        if let Some(existing) = self.block_at(p[0], p[1], p[2])
            && is_water_source(existing)
        {
            state = set_property(state, "waterlogged", "true");
        }
        self.set_world_block(p[0], p[1], p[2], state);
    }

    /// `TreeFeature.doPlace`.
    fn place_tree(&mut self, tree: &Tree, random: &mut WorldgenRandom, origin: [i32; 3]) {
        let tp = &tree.trunk_placer;
        let tree_height = tp.base_height
            + random.next_i32_bound(tp.height_rand_a + 1)
            + random.next_i32_bound(tp.height_rand_b + 1);
        let foliage_height = match &tree.foliage_placer.kind {
            FoliageKind::Blob { height }
            | FoliageKind::Bush { height }
            | FoliageKind::Jungle { height } => *height,
            FoliageKind::Fancy { height } => *height,
            FoliageKind::Spruce { trunk_height } => {
                (tree_height - trunk_height.sample(random)).max(4)
            }
            FoliageKind::Pine { height } => height.sample(random),
            FoliageKind::Acacia => 0,
            FoliageKind::DarkOak => 4,
            FoliageKind::MegaPine { crown_height } => crown_height.sample(random),
            FoliageKind::Cherry { height, .. } => height.sample(random),
            FoliageKind::RandomSpread { foliage_height, .. } => foliage_height.sample(random),
            FoliageKind::Poplar { height, .. } => height.sample(random),
        };
        let trunk_top = tree_height - foliage_height;
        let foliage_radius = match &tree.foliage_placer.kind {
            FoliageKind::Spruce { .. } => {
                tree.foliage_placer.radius.sample(random)
                    + random.next_i32_bound((trunk_top + 1).max(1))
            }
            FoliageKind::Pine { .. } => {
                tree.foliage_placer.radius.sample(random)
                    + random.next_i32_bound((trunk_top + 1).max(1))
            }
            _ => tree.foliage_placer.radius.sample(random),
        };
        let max_y = self.min_y + self.depth;
        if origin[1] < self.min_y + 1 || origin[1] + tree_height + 1 > max_y {
            return;
        }
        let mut max_free = tree_height;
        'free: for y in 0..=(tree_height + 1) {
            let r = tree.minimum_size.size_at_height(tree_height, y);
            for dx in -r..=r {
                for dz in -r..=r {
                    if !self.tree_is_free([origin[0] + dx, origin[1] + y, origin[2] + dz]) {
                        max_free = y - 2;
                        break 'free;
                    }
                }
            }
        }
        if max_free < tree_height {
            let Some(min_clip) = tree.minimum_size.min_clipped_height() else {
                return;
            };
            if max_free < min_clip {
                return;
            }
        }
        let mut logs = Vec::new();
        let attachments = self.tree_place_trunk(tree, random, max_free, origin, &mut logs);
        for att in attachments {
            let offset = tree.foliage_placer.offset.sample(random);
            self.tree_place_foliage(
                tree,
                random,
                max_free,
                &att,
                foliage_height,
                foliage_radius,
                offset,
            );
        }
        if !tree.decorators.is_empty() {
            logs.sort_unstable();
            logs.dedup();
            self.tree_apply_decorators(tree, random, &logs);
        }
    }

    fn tree_place_trunk(
        &mut self,
        tree: &Tree,
        random: &mut WorldgenRandom,
        free_height: i32,
        origin: [i32; 3],
        logs: &mut Vec<[i32; 3]>,
    ) -> Vec<FoliageAttachment> {
        const HDIRS: [[i32; 2]; 4] = [[0, -1], [1, 0], [0, 1], [-1, 0]];
        match &tree.trunk_placer.kind {
            TrunkKind::Straight => {
                self.tree_place_below(tree, random, [origin[0], origin[1] - 1, origin[2]]);
                for y in 0..free_height {
                    let p = [origin[0], origin[1] + y, origin[2]];
                    if self.tree_place_log(tree, random, p) {
                        logs.push(p);
                    }
                }
                vec![FoliageAttachment {
                    pos: [origin[0], origin[1] + free_height, origin[2]],
                    radius_offset: 0,
                    double_trunk: false,
                }]
            }
            TrunkKind::Forking => {
                self.tree_place_below(tree, random, [origin[0], origin[1] - 1, origin[2]]);
                let mut out = Vec::new();
                let dir = HDIRS[random.next_i32_bound(4) as usize];
                let lean_start = free_height - random.next_i32_bound(4) - 1;
                let mut lean_steps = 3 - random.next_i32_bound(3);
                let (mut cx, mut cz) = (origin[0], origin[2]);
                let mut top_y = None;
                for y in 0..free_height {
                    let wy = origin[1] + y;
                    if y >= lean_start && lean_steps > 0 {
                        cx += dir[0];
                        cz += dir[1];
                        lean_steps -= 1;
                    }
                    if self.tree_place_log(tree, random, [cx, wy, cz]) {
                        top_y = Some(wy + 1);
                    }
                }
                if let Some(ty) = top_y {
                    out.push(FoliageAttachment {
                        pos: [cx, ty, cz],
                        radius_offset: 1,
                        double_trunk: false,
                    });
                }
                let (mut bx, mut bz) = (origin[0], origin[2]);
                let dir2 = HDIRS[random.next_i32_bound(4) as usize];
                if dir2 != dir {
                    let branch_y = lean_start - random.next_i32_bound(2) - 1;
                    let mut steps = 1 + random.next_i32_bound(3);
                    let mut btop = None;
                    let mut y = branch_y;
                    while y < free_height && steps > 0 {
                        if y >= 1 {
                            let wy = origin[1] + y;
                            bx += dir2[0];
                            bz += dir2[1];
                            if self.tree_place_log(tree, random, [bx, wy, bz]) {
                                btop = Some(wy + 1);
                            }
                        }
                        y += 1;
                        steps -= 1;
                    }
                    if let Some(ty) = btop {
                        out.push(FoliageAttachment {
                            pos: [bx, ty, bz],
                            radius_offset: 0,
                            double_trunk: false,
                        });
                    }
                }
                out
            }
            TrunkKind::Giant => {
                for (dx, dz) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    self.tree_place_below(
                        tree,
                        random,
                        [origin[0] + dx, origin[1] - 1, origin[2] + dz],
                    );
                }
                for y in 0..free_height {
                    self.tree_place_log(tree, random, [origin[0], origin[1] + y, origin[2]]);
                    if y < free_height - 1 {
                        self.tree_place_log(
                            tree,
                            random,
                            [origin[0] + 1, origin[1] + y, origin[2]],
                        );
                        self.tree_place_log(
                            tree,
                            random,
                            [origin[0] + 1, origin[1] + y, origin[2] + 1],
                        );
                        self.tree_place_log(
                            tree,
                            random,
                            [origin[0], origin[1] + y, origin[2] + 1],
                        );
                    }
                }
                vec![FoliageAttachment {
                    pos: [origin[0], origin[1] + free_height, origin[2]],
                    radius_offset: 0,
                    double_trunk: true,
                }]
            }
            TrunkKind::DarkOak => {
                for (dx, dz) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    self.tree_place_below(
                        tree,
                        random,
                        [origin[0] + dx, origin[1] - 1, origin[2] + dz],
                    );
                }
                let mut out = Vec::new();
                let dir = HDIRS[random.next_i32_bound(4) as usize];
                let bend_y = free_height - random.next_i32_bound(4);
                let mut bend_steps = 2 - random.next_i32_bound(3);
                let (mut cx, mut cz) = (origin[0], origin[2]);
                let top_y = origin[1] + free_height - 1;
                for y in 0..free_height {
                    if y >= bend_y && bend_steps > 0 {
                        cx += dir[0];
                        cz += dir[1];
                        bend_steps -= 1;
                    }
                    let wy = origin[1] + y;
                    if self.tree_is_free([cx, wy, cz]) {
                        for (dx, dz) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                            self.tree_place_log(tree, random, [cx + dx, wy, cz + dz]);
                        }
                    }
                }
                out.push(FoliageAttachment {
                    pos: [cx, top_y, cz],
                    radius_offset: 0,
                    double_trunk: true,
                });
                for dx in -1..=2 {
                    for dz in -1..=2 {
                        if (!(0..=1).contains(&dx) || !(0..=1).contains(&dz))
                            && random.next_i32_bound(3) <= 0
                        {
                            let bh = random.next_i32_bound(3) + 2;
                            for i in 0..bh {
                                self.tree_place_log(
                                    tree,
                                    random,
                                    [origin[0] + dx, top_y - i - 1, origin[2] + dz],
                                );
                            }
                            out.push(FoliageAttachment {
                                pos: [cx + dx, top_y, cz + dz],
                                radius_offset: 0,
                                double_trunk: false,
                            });
                        }
                    }
                }
                out
            }
            TrunkKind::Fancy => {
                let total_h = free_height + 2;
                let trunk_h = (f64::from(total_h) * 0.618).floor() as i32;
                self.tree_place_below(tree, random, [origin[0], origin[1] - 1, origin[2]]);
                let branches_per_y =
                    ((1.382 + (f64::from(total_h) / 13.0).powi(2)).floor() as i32).max(1);
                let branch_top = origin[1] + trunk_h;
                let mut rel_y = total_h - 5;
                let mut nodes: Vec<([i32; 3], i32)> =
                    vec![([origin[0], origin[1] + rel_y, origin[2]], branch_top)];
                while rel_y >= 0 {
                    let shape = fancy_tree_shape(total_h, rel_y);
                    if shape >= 0.0 {
                        for _ in 0..branches_per_y {
                            let len =
                                1.0 * f64::from(shape) * (f64::from(random.next_f32()) + 0.328);
                            let angle = f64::from(random.next_f32()) * 2.0 * std::f64::consts::PI;
                            let bx = len * angle.sin() + 0.5;
                            let bz = len * angle.cos() + 0.5;
                            let tip = [
                                origin[0] + bx.floor() as i32,
                                origin[1] + rel_y - 1,
                                origin[2] + bz.floor() as i32,
                            ];
                            let above = [tip[0], tip[1] + 5, tip[2]];
                            if self.fancy_make_limb(tree, random, tip, above, false) {
                                let dx = f64::from(origin[0] - tip[0]);
                                let dz = f64::from(origin[2] - tip[2]);
                                let base_y = f64::from(tip[1]) - (dx * dx + dz * dz).sqrt() * 0.381;
                                let by = if base_y > f64::from(branch_top) {
                                    branch_top
                                } else {
                                    base_y as i32
                                };
                                let start = [origin[0], by, origin[2]];
                                if self.fancy_make_limb(tree, random, start, tip, false) {
                                    nodes.push((tip, by));
                                }
                            }
                        }
                    }
                    rel_y -= 1;
                }
                self.fancy_make_limb(
                    tree,
                    random,
                    origin,
                    [origin[0], branch_top, origin[2]],
                    true,
                );
                for &(tip, by) in &nodes {
                    if f64::from(by - origin[1]) >= f64::from(total_h) * 0.2 {
                        self.fancy_make_limb(tree, random, [origin[0], by, origin[2]], tip, true);
                    }
                }
                nodes
                    .into_iter()
                    .filter(|&(_, by)| f64::from(by - origin[1]) >= f64::from(total_h) * 0.2)
                    .map(|(tip, _)| FoliageAttachment {
                        pos: tip,
                        radius_offset: 0,
                        double_trunk: false,
                    })
                    .collect()
            }
            TrunkKind::Bending {
                min_height_for_leaves,
                bend_length,
            } => {
                let dir = HDIRS[random.next_i32_bound(4) as usize];
                let top_h = free_height - 1;
                let mut cur = origin;
                self.tree_place_below(tree, random, [cur[0], cur[1] - 1, cur[2]]);
                let mut out = Vec::new();
                for i in 0..=top_h {
                    if i + 1 >= top_h + random.next_i32_bound(2) {
                        cur[0] += dir[0];
                        cur[2] += dir[1];
                    }
                    if self.tree_valid_pos(cur) {
                        if self.tree_place_log(tree, random, cur) {
                            logs.push(cur);
                        }
                        if i >= *min_height_for_leaves {
                            out.push(FoliageAttachment {
                                pos: cur,
                                radius_offset: 0,
                                double_trunk: false,
                            });
                        }
                    }
                    cur[1] += 1;
                }
                let blen = bend_length.sample(random);
                for _ in 0..=blen {
                    if self.tree_valid_pos(cur) && self.tree_place_log(tree, random, cur) {
                        logs.push(cur);
                    }
                    out.push(FoliageAttachment {
                        pos: cur,
                        radius_offset: 0,
                        double_trunk: false,
                    });
                    cur[0] += dir[0];
                    cur[2] += dir[1];
                }
                out
            }
            TrunkKind::Cherry {
                branch_count,
                branch_horizontal_length,
                branch_start_offset,
                branch_end_offset,
            } => {
                self.tree_place_below(tree, random, [origin[0], origin[1] - 1, origin[2]]);
                let b1_start = (free_height - 1
                    + between(random, branch_start_offset.0, branch_start_offset.1))
                .max(0);
                let mut b2_start = (free_height - 1
                    + between(random, branch_start_offset.0, branch_start_offset.1 - 1))
                .max(0);
                if b2_start >= b1_start {
                    b2_start += 1;
                }
                let count = branch_count.sample(random);
                let has_three = count == 3;
                let has_two_plus = count >= 2;
                let trunk_h = if has_three {
                    free_height
                } else if has_two_plus {
                    b1_start.max(b2_start) + 1
                } else {
                    b1_start + 1
                };
                for y in 0..trunk_h {
                    let p = [origin[0], origin[1] + y, origin[2]];
                    if self.tree_place_log(tree, random, p) {
                        logs.push(p);
                    }
                }
                let mut out = Vec::new();
                if has_three {
                    out.push(FoliageAttachment {
                        pos: [origin[0], origin[1] + trunk_h, origin[2]],
                        radius_offset: 0,
                        double_trunk: false,
                    });
                }
                let dir_idx = random.next_i32_bound(4) as usize;
                let mut place_branch = |this: &mut Self,
                                        rng: &mut WorldgenRandom,
                                        start_y: i32,
                                        dir: [i32; 2],
                                        with_side: bool| {
                    let axis = if dir[0] != 0 { "x" } else { "z" };
                    let mut p = [origin[0], origin[1] + start_y, origin[2]];
                    let end_y = free_height - 1 + branch_end_offset.sample(rng);
                    let horiz = branch_horizontal_length.sample(rng)
                        + i32::from(with_side || end_y < start_y);
                    let steps = if end_y < start_y { horiz } else { horiz - 1 };
                    for _ in 0..steps {
                        p[0] += dir[0];
                        p[2] += dir[1];
                        if this.tree_place_log_axis(tree, rng, p, axis) {
                            logs.push(p);
                        }
                    }
                    let y_dir = if end_y > start_y { 1 } else { -1 };
                    while p[1] != origin[1] + end_y {
                        p[1] += y_dir;
                        if this.tree_place_log(tree, rng, p) {
                            logs.push(p);
                        }
                    }
                    FoliageAttachment {
                        pos: [p[0], p[1] + 1, p[2]],
                        radius_offset: 0,
                        double_trunk: false,
                    }
                };
                out.push(place_branch(self, random, b1_start, HDIRS[dir_idx], false));
                if has_two_plus {
                    let opp = HDIRS[(dir_idx + 2) % 4];
                    out.push(place_branch(self, random, b2_start, opp, true));
                }
                out
            }
            TrunkKind::MegaJungle => {
                for (dx, dz) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    self.tree_place_below(
                        tree,
                        random,
                        [origin[0] + dx, origin[1] - 1, origin[2] + dz],
                    );
                }
                for y in 0..free_height {
                    for (dx, dz) in [(0, 0), (1, 0), (1, 1), (0, 1)] {
                        let p = [origin[0] + dx, origin[1] + y, origin[2] + dz];
                        if self.tree_place_log(tree, random, p) {
                            logs.push(p);
                        }
                    }
                }
                let mut out = vec![FoliageAttachment {
                    pos: [origin[0], origin[1] + free_height, origin[2]],
                    radius_offset: 0,
                    double_trunk: true,
                }];
                let mut y = free_height - 2 - random.next_i32_bound(4);
                while y > free_height / 2 {
                    let angle = random.next_f32() * std::f32::consts::TAU;
                    let (mut bx, mut bz) = (0, 0);
                    for s in 0..5 {
                        bx = (1.5 + angle.cos() * s as f32) as i32;
                        bz = (1.5 + angle.sin() * s as f32) as i32;
                        let p = [origin[0] + bx, origin[1] + y - 3 + s / 2, origin[2] + bz];
                        if self.tree_place_log(tree, random, p) {
                            logs.push(p);
                        }
                    }
                    out.push(FoliageAttachment {
                        pos: [origin[0] + bx, origin[1] + y, origin[2] + bz],
                        radius_offset: -2,
                        double_trunk: false,
                    });
                    y -= 2 + random.next_i32_bound(4);
                }
                out
            }
            TrunkKind::UpwardsBranching {
                extra_branch_steps,
                place_branch_prob,
                extra_branch_length,
            } => {
                let mut out = Vec::new();
                for y in 0..free_height {
                    let p = [origin[0], origin[1] + y, origin[2]];
                    if self.tree_place_log(tree, random, p) {
                        logs.push(p);
                        if y < free_height - 1 && random.next_f32() < *place_branch_prob {
                            let dir = HDIRS[random.next_i32_bound(4) as usize];
                            let len = extra_branch_length.sample(random);
                            let steps = extra_branch_steps.sample(random);
                            let mut cur = p;
                            let mut remaining = len;
                            for _ in 0..steps {
                                cur[0] += dir[0];
                                cur[2] += dir[1];
                                if remaining > 0 {
                                    remaining -= 1;
                                } else {
                                    cur[1] += 1;
                                }
                                if self.tree_place_log(tree, random, cur) {
                                    logs.push(cur);
                                }
                            }
                            out.push(FoliageAttachment {
                                pos: [cur[0], cur[1] + 1, cur[2]],
                                radius_offset: 0,
                                double_trunk: false,
                            });
                        }
                    }
                }
                out.push(FoliageAttachment {
                    pos: [origin[0], origin[1] + free_height, origin[2]],
                    radius_offset: 0,
                    double_trunk: false,
                });
                out
            }
            TrunkKind::Poplar {
                trunk_height_above_branches,
                branch_amount,
            } => {
                self.tree_place_below(tree, random, [origin[0], origin[1] - 1, origin[2]]);
                let branch_y = free_height - trunk_height_above_branches.sample(random);
                let mut placed_branches = 0;
                let max_branches = branch_amount.sample(random);
                for y in 0..free_height {
                    let p = [origin[0], origin[1] + y, origin[2]];
                    if self.tree_place_log(tree, random, p) {
                        logs.push(p);
                    }
                    if y >= branch_y && y < free_height - 1 && placed_branches < max_branches {
                        let dir = HDIRS[random.next_i32_bound(4) as usize];
                        let axis = if dir[0] != 0 { "x" } else { "z" };
                        let bp = [p[0] + dir[0], p[1], p[2] + dir[1]];
                        if self.tree_place_log_axis(tree, random, bp, axis) {
                            logs.push(bp);
                            placed_branches += 1;
                        }
                    }
                }
                vec![FoliageAttachment {
                    pos: [origin[0], origin[1] + free_height, origin[2]],
                    radius_offset: 0,
                    double_trunk: false,
                }]
            }
        }
    }

    fn fancy_make_limb(
        &mut self,
        tree: &Tree,
        random: &mut WorldgenRandom,
        from: [i32; 3],
        to: [i32; 3],
        place: bool,
    ) -> bool {
        if !place && from == to {
            return true;
        }
        let d = [to[0] - from[0], to[1] - from[1], to[2] - from[2]];
        let steps = d[0].abs().max(d[1].abs()).max(d[2].abs());
        if steps == 0 {
            return true;
        }
        let step = [
            f64::from(d[0]) / f64::from(steps),
            f64::from(d[1]) / f64::from(steps),
            f64::from(d[2]) / f64::from(steps),
        ];
        for i in 0..=steps {
            let p = [
                from[0] + (0.5 + f64::from(i) * step[0]).floor() as i32,
                from[1] + (0.5 + f64::from(i) * step[1]).floor() as i32,
                from[2] + (0.5 + f64::from(i) * step[2]).floor() as i32,
            ];
            if place {
                let ax = (p[0] - from[0]).abs();
                let az = (p[2] - from[2]).abs();
                let axis = if ax.max(az) > 0 {
                    if ax > az { "x" } else { "z" }
                } else {
                    "y"
                };
                self.tree_place_log_axis(tree, random, p, axis);
            } else if !self.tree_is_free(p) {
                return false;
            }
        }
        true
    }

    #[allow(clippy::too_many_arguments)]
    fn tree_place_foliage(
        &mut self,
        tree: &Tree,
        random: &mut WorldgenRandom,
        _max_free: i32,
        att: &FoliageAttachment,
        foliage_height: i32,
        foliage_radius: i32,
        offset: i32,
    ) {
        let base_r = foliage_radius + att.radius_offset;
        match &tree.foliage_placer.kind {
            FoliageKind::Blob { .. } => {
                for y in (offset - foliage_height..=offset).rev() {
                    let r = (base_r - 1 - y / 2).max(0);
                    self.tree_leaves_row(
                        tree,
                        random,
                        att.pos,
                        r,
                        y,
                        att.double_trunk,
                        |rng, dx, dy, dz, rad, _| {
                            dx == rad && dz == rad && (rng.next_i32_bound(2) == 0 || dy == 0)
                        },
                    );
                }
            }
            FoliageKind::Fancy { .. } => {
                for y in (offset - foliage_height..=offset).rev() {
                    let r = base_r
                        + if y != offset && y != offset - foliage_height {
                            1
                        } else {
                            0
                        };
                    self.tree_leaves_row(
                        tree,
                        random,
                        att.pos,
                        r,
                        y,
                        att.double_trunk,
                        |_, dx, _, dz, rad, _| fancy_foliage_skips(dx, dz, rad),
                    );
                }
            }
            FoliageKind::Spruce { .. } => {
                let mut cur_r = random.next_i32_bound(2);
                let mut max_r = 1;
                let mut min_r = 0;
                for dy in 0..=foliage_height {
                    self.tree_leaves_row(
                        tree,
                        random,
                        att.pos,
                        cur_r,
                        offset - dy,
                        att.double_trunk,
                        |_, dx, _, dz, rad, _| dx == rad && dz == rad && rad > 0,
                    );
                    if cur_r >= max_r {
                        cur_r = min_r;
                        min_r = 1;
                        max_r = (max_r + 1).min(base_r);
                    } else {
                        cur_r += 1;
                    }
                }
            }
            FoliageKind::Pine { .. } => {
                let mut cur_r = 0;
                for y in (offset - foliage_height..=offset).rev() {
                    self.tree_leaves_row(
                        tree,
                        random,
                        att.pos,
                        cur_r,
                        y,
                        att.double_trunk,
                        |_, dx, _, dz, rad, _| dx == rad && dz == rad && rad > 0,
                    );
                    if cur_r >= 1 && y == offset - foliage_height + 1 {
                        cur_r -= 1;
                    } else if cur_r < base_r {
                        cur_r += 1;
                    }
                }
            }
            FoliageKind::Acacia => {
                let top = [att.pos[0], att.pos[1] + offset, att.pos[2]];
                self.tree_leaves_row(
                    tree,
                    random,
                    top,
                    base_r,
                    -1,
                    att.double_trunk,
                    |_, dx, dy, dz, rad, _| {
                        if dy == 0 {
                            (dx > 1 || dz > 1) && dx != 0 && dz != 0
                        } else {
                            dx == rad && dz == rad && rad > 0
                        }
                    },
                );
                self.tree_leaves_row(
                    tree,
                    random,
                    top,
                    base_r - 1,
                    0,
                    att.double_trunk,
                    |_, dx, _, dz, _, _| (dx > 1 || dz > 1) && dx != 0 && dz != 0,
                );
                self.tree_leaves_row(
                    tree,
                    random,
                    top,
                    base_r - 1,
                    -1,
                    att.double_trunk,
                    |_, dx, _, dz, rad, _| dx == rad && dz == rad && rad > 0,
                );
            }
            FoliageKind::DarkOak => {
                let top = [att.pos[0], att.pos[1] + offset, att.pos[2]];
                let dbl = att.double_trunk;
                if dbl {
                    self.tree_leaves_row(tree, random, top, base_r + 2, -1, dbl, dark_oak_skip);
                    self.tree_leaves_row(tree, random, top, base_r + 3, 0, dbl, dark_oak_skip);
                    self.tree_leaves_row(tree, random, top, base_r + 2, 1, dbl, dark_oak_skip);
                    if random.next_bool() {
                        self.tree_leaves_row(tree, random, top, base_r, 2, dbl, dark_oak_skip);
                    }
                } else {
                    self.tree_leaves_row(tree, random, top, base_r + 2, -1, dbl, dark_oak_skip);
                    self.tree_leaves_row(tree, random, top, base_r + 1, 0, dbl, dark_oak_skip);
                }
            }
            FoliageKind::Bush { .. } => {
                for y in (offset - foliage_height..=offset).rev() {
                    let r = (base_r - 1 - y).max(0);
                    self.tree_leaves_row(
                        tree,
                        random,
                        att.pos,
                        r,
                        y,
                        att.double_trunk,
                        |rng, dx, _, dz, rad, _| {
                            dx == rad && dz == rad && rng.next_i32_bound(2) == 0
                        },
                    );
                }
            }
            FoliageKind::MegaPine { .. } => {
                let top = att.pos;
                let mut prev = 0;
                for y in top[1] - foliage_height + offset..=top[1] + offset {
                    let dy = top[1] - y;
                    let r = base_r + ((dy as f32 / foliage_height as f32) * 3.5).floor() as i32;
                    let cur = if dy > 0 && r == prev && (y & 1) == 0 {
                        r + 1
                    } else {
                        r
                    };
                    self.tree_leaves_row(
                        tree,
                        random,
                        [top[0], y, top[2]],
                        cur,
                        0,
                        att.double_trunk,
                        |_, dx, _, dz, rad, _| dx + dz >= 7 || dx * dx + dz * dz > rad * rad,
                    );
                    prev = r;
                }
            }
            FoliageKind::Jungle { .. } => {
                let extra = if att.double_trunk {
                    foliage_height
                } else {
                    1 + random.next_i32_bound(2)
                };
                for y in (offset - extra..=offset).rev() {
                    let r = base_r + 1 - y;
                    self.tree_leaves_row(
                        tree,
                        random,
                        att.pos,
                        r,
                        y,
                        att.double_trunk,
                        |rng, dx, _, dz, rad, _| {
                            if dx + dz >= 7 {
                                true
                            } else {
                                dx * dx + dz * dz > rad * rad
                                    || (dx == rad && dz == rad && rng.next_i32_bound(2) == 0)
                            }
                        },
                    );
                }
            }
            FoliageKind::Cherry {
                wide_bottom_hole_chance,
                corner_hole_chance,
                hanging_chance,
                hanging_ext_chance,
                ..
            } => {
                let top = [att.pos[0], att.pos[1] + offset, att.pos[2]];
                let r = base_r;
                self.tree_leaves_row(
                    tree,
                    random,
                    top,
                    r - 2,
                    foliage_height - 1,
                    att.double_trunk,
                    |rng, dx, _, dz, rad, _| {
                        dx == rad && dz == rad && rng.next_f32() < *corner_hole_chance
                    },
                );
                self.tree_leaves_row(
                    tree,
                    random,
                    top,
                    r - 1,
                    foliage_height - 2,
                    att.double_trunk,
                    |rng, dx, _, dz, rad, _| {
                        dx == rad && dz == rad && rng.next_f32() < *corner_hole_chance
                    },
                );
                for y in (0..=(foliage_height - 3)).rev() {
                    self.tree_leaves_row(
                        tree,
                        random,
                        top,
                        r,
                        y,
                        att.double_trunk,
                        |rng, dx, _, dz, rad, _| {
                            dx == rad && dz == rad && rng.next_f32() < *corner_hole_chance
                        },
                    );
                }
                self.tree_leaves_row(
                    tree,
                    random,
                    top,
                    r,
                    -1,
                    att.double_trunk,
                    |rng, dx, _, dz, rad, _| {
                        if dx == rad && dz == rad {
                            true
                        } else {
                            (dx == rad || dz == rad) && rng.next_f32() < *wide_bottom_hole_chance
                        }
                    },
                );
                for dx in -r..=r {
                    for dz in -r..=r {
                        if (dx.abs() == r || dz.abs() == r) && random.next_f32() < *hanging_chance {
                            self.tree_place_leaf(
                                tree,
                                random,
                                [top[0] + dx, top[1] - 2, top[2] + dz],
                            );
                            if random.next_f32() < *hanging_ext_chance {
                                self.tree_place_leaf(
                                    tree,
                                    random,
                                    [top[0] + dx, top[1] - 3, top[2] + dz],
                                );
                            }
                        }
                    }
                }
            }
            FoliageKind::RandomSpread { attempts, .. } => {
                let top = [att.pos[0], att.pos[1] + offset, att.pos[2]];
                for _ in 0..*attempts {
                    let dx = random.next_i32_bound(base_r + 1) - random.next_i32_bound(base_r + 1);
                    let dy = random.next_i32_bound(foliage_height + 1)
                        - random.next_i32_bound(foliage_height + 1);
                    let dz = random.next_i32_bound(base_r + 1) - random.next_i32_bound(base_r + 1);
                    self.tree_place_leaf(tree, random, [top[0] + dx, top[1] + dy, top[2] + dz]);
                }
            }
            FoliageKind::Poplar {
                side_hole_chance, ..
            } => {
                let top = [att.pos[0], att.pos[1] + offset, att.pos[2]];
                let r = (base_r - 1).max(1);
                let _flip = random.next_bool();
                for y in (0..foliage_height).rev() {
                    let layer_r = if y == foliage_height - 1 {
                        (r - 2).max(1)
                    } else if y == foliage_height - 2 || y == 0 {
                        (r - 1).max(1)
                    } else {
                        r
                    };
                    self.tree_leaves_row(
                        tree,
                        random,
                        top,
                        layer_r,
                        y,
                        att.double_trunk,
                        |rng, dx, _, dz, rad, _| {
                            dx * dx + dz * dz > rad * rad + 1
                                || ((dx == rad || dz == rad) && rng.next_f32() < *side_hole_chance)
                        },
                    );
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn tree_leaves_row<F>(
        &mut self,
        tree: &Tree,
        random: &mut WorldgenRandom,
        center: [i32; 3],
        radius: i32,
        dy: i32,
        double_trunk: bool,
        mut skip: F,
    ) where
        F: FnMut(&mut WorldgenRandom, i32, i32, i32, i32, bool) -> bool,
    {
        let extra = i32::from(double_trunk);
        for dx in -radius..=(radius + extra) {
            for dz in -radius..=(radius + extra) {
                let (adx, adz) = if double_trunk {
                    (
                        (dx).abs().min((dx - 1).abs()),
                        (dz).abs().min((dz - 1).abs()),
                    )
                } else {
                    (dx.abs(), dz.abs())
                };
                if skip(random, adx, dy, adz, radius, double_trunk) {
                    continue;
                }
                self.tree_place_leaf(
                    tree,
                    random,
                    [center[0] + dx, center[1] + dy, center[2] + dz],
                );
            }
        }
    }

    fn tree_apply_decorators(
        &mut self,
        tree: &Tree,
        random: &mut WorldgenRandom,
        logs: &[[i32; 3]],
    ) {
        let vine = ferrite_data::blocks::default_state("minecraft:vine").unwrap_or(0);
        for dec in &tree.decorators {
            match dec {
                TreeDecorator::TrunkVine => {
                    if vine == 0 {
                        continue;
                    }
                    for &p in logs {
                        for (dx, dz, prop) in [
                            (-1, 0, "east"),
                            (1, 0, "west"),
                            (0, -1, "south"),
                            (0, 1, "north"),
                        ] {
                            if random.next_i32_bound(3) > 0 {
                                let t = [p[0] + dx, p[1], p[2] + dz];
                                if self.is_air(t[0], t[1], t[2]) {
                                    self.set_world_block(
                                        t[0],
                                        t[1],
                                        t[2],
                                        set_property(vine, prop, "true"),
                                    );
                                }
                            }
                        }
                    }
                }
                TreeDecorator::LeaveVine(_prob) => {}
                TreeDecorator::Cocoa(prob) => {
                    if random.next_f32() >= *prob || logs.is_empty() {
                        continue;
                    }
                    let Some(cocoa) = ferrite_data::blocks::default_state("minecraft:cocoa") else {
                        continue;
                    };
                    let min_y = logs.iter().map(|p| p[1]).min().unwrap_or(0);
                    for &p in logs {
                        if p[1] - min_y <= 2 {
                            for (dx, dz, facing) in [
                                (0, -1, "south"),
                                (0, 1, "north"),
                                (-1, 0, "east"),
                                (1, 0, "west"),
                            ] {
                                if random.next_f32() <= 0.25 {
                                    let t = [p[0] + dx, p[1], p[2] + dz];
                                    if self.is_air(t[0], t[1], t[2]) {
                                        let age = random.next_i32_bound(3).to_string();
                                        let st = set_property(
                                            set_property(cocoa, "facing", facing),
                                            "age",
                                            &age,
                                        );
                                        self.set_world_block(t[0], t[1], t[2], st);
                                    }
                                }
                            }
                        }
                    }
                }
                TreeDecorator::AlterGround(provider) => {
                    let Some(min_y) = logs.iter().map(|p| p[1]).min() else {
                        continue;
                    };
                    for &r in logs.iter().filter(|p| p[1] == min_y) {
                        for dx in -2i32..=2 {
                            for dz in -2i32..=2 {
                                if dx.abs() == 2 && dz.abs() == 2 {
                                    continue;
                                }
                                for dy in (-3..=2).rev() {
                                    let p = [r[0] + dx, r[1] + dy, r[2] + dz];
                                    if self
                                        .block_at(p[0], p[1], p[2])
                                        .is_some_and(|s| Self::tag_has("minecraft:dirt", s))
                                    {
                                        let st = self.sample_provider(provider, random, p);
                                        self.set_world_block(p[0], p[1], p[2], st);
                                        break;
                                    }
                                    if !self.is_air(p[0], p[1], p[2]) && dy < 0 {
                                        break;
                                    }
                                }
                            }
                        }
                    }
                }
                TreeDecorator::PlaceOnGround {
                    tries,
                    radius,
                    height,
                    provider,
                } => {
                    let Some(min_y) = logs.iter().map(|p| p[1]).min() else {
                        continue;
                    };
                    let roots: Vec<[i32; 3]> =
                        logs.iter().copied().filter(|p| p[1] == min_y).collect();
                    if roots.is_empty() {
                        continue;
                    }
                    let min_x = roots.iter().map(|p| p[0]).min().unwrap() - *radius;
                    let max_x = roots.iter().map(|p| p[0]).max().unwrap() + *radius;
                    let min_z = roots.iter().map(|p| p[2]).min().unwrap() - *radius;
                    let max_z = roots.iter().map(|p| p[2]).max().unwrap() + *radius;
                    for _ in 0..*tries {
                        let px = between(random, min_x, max_x);
                        let py = between(random, min_y - *height, min_y + *height);
                        let pz = between(random, min_z, max_z);
                        if self.is_air(px, py, pz)
                            && self
                                .block_at(px, py - 1, pz)
                                .is_some_and(|s| ferrite_data::block_props::get(s).full_collision)
                        {
                            let st = self.sample_provider(provider, random, [px, py, pz]);
                            self.set_world_block(px, py, pz, st);
                        }
                    }
                }
                TreeDecorator::Beehive(prob) => {
                    if random.next_f32() >= *prob || logs.is_empty() {
                        continue;
                    }
                    let Some(nest) = ferrite_data::blocks::default_state("minecraft:bee_nest")
                    else {
                        continue;
                    };
                    let log_min = logs.iter().map(|p| p[1]).min().unwrap();
                    let target_y = log_min + 2;
                    for &p in logs {
                        if p[1] == target_y {
                            let nest_pos = [p[0], p[1], p[2] + 1];
                            if self.is_air(nest_pos[0], nest_pos[1], nest_pos[2]) {
                                self.set_world_block(
                                    nest_pos[0],
                                    nest_pos[1],
                                    nest_pos[2],
                                    set_property(nest, "facing", "south"),
                                );
                                break;
                            }
                        }
                    }
                }
                TreeDecorator::CreakingHeart(prob) => {
                    if random.next_f32() >= *prob || logs.is_empty() {
                        continue;
                    }
                    let Some(heart) =
                        ferrite_data::blocks::default_state("minecraft:creaking_heart")
                    else {
                        continue;
                    };
                    let pick = logs[random.next_i32_bound(logs.len() as i32) as usize];
                    self.set_world_block(pick[0], pick[1], pick[2], heart);
                }
            }
        }
    }

    /// `DiskFeature.place`.
    fn place_disk(&mut self, disk: &Disk, random: &mut WorldgenRandom, origin: [i32; 3]) {
        let top = origin[1] + disk.half_height;
        let bottom = origin[1] - disk.half_height - 1;
        let r = disk.radius.sample(random);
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
                    let state = self.sample_provider(&disk.provider, random, pos);
                    self.set_world_block(x, y, z, state);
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

        let mut overlay: FxMap<[i32; 3], u16> = FxMap::default();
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

    fn iceberg_get(&self, overlay: &FxMap<[i32; 3], u16>, p: [i32; 3]) -> Option<u16> {
        overlay
            .get(&p)
            .copied()
            .or_else(|| self.block_at(p[0], p[1], p[2]))
    }

    fn iceberg_set(&mut self, overlay: &mut FxMap<[i32; 3], u16>, p: [i32; 3], state: u16) {
        overlay.insert(p, state);
        self.set_world_block(p[0], p[1], p[2], state);
    }

    #[allow(clippy::too_many_arguments)]
    fn iceberg_gen_block(
        &mut self,
        overlay: &mut FxMap<[i32; 3], u16>,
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
        overlay: &mut FxMap<[i32; 3], u16>,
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
        overlay: &mut FxMap<[i32; 3], u16>,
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
        overlay: &mut FxMap<[i32; 3], u16>,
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
        overlay: &mut FxMap<[i32; 3], u16>,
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
                    self.set_world_block(p[0], p[1], p[2], if y >= 4 { cave_air } else { fluid });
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
                        {
                            self.set_world_block(p[0], p[1], p[2], barrier);
                        }
                    }
                }
            }
        }
    }

    /// `GeodeFeature.safeSetBlock`: not over `#features_cannot_replace`.
    fn geode_set(&mut self, g: &Geode, pos: [i32; 3], state: u16) {
        // Vanilla writes through `WorldGenLevel.setBlock`, which also reaches the chunks of the
        // write radius. Cells outside the chunk being written therefore go to the overlay, so the
        // crystal pass of the same geode (and later features) read the layers a neighbour's geode
        // placed there.
        let Some(current) = self.block_at(pos[0], pos[1], pos[2]) else {
            return;
        };
        if !g
            .cannot_replace
            .get(usize::from(current))
            .copied()
            .unwrap_or(false)
        {
            self.set_world_block(pos[0], pos[1], pos[2], state);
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
        let mut data = std::mem::take(&mut self.scratch.ore_data);
        data.clear();
        data.resize(size * 4, 0.0);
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
        // Vanilla walks every cell of every sphere and skips the ones already tried. Here a
        // row of z cells is one bit mask, so only new cells are visited, in the same
        // x, y, z order; the squared distances are computed once per axis and sphere.
        let mut tested = std::mem::take(&mut self.scratch.tested);
        let rows = size_xz as usize + 1;
        let layers = size_y as usize + 1;
        debug_assert!(size_xz < 63, "vanilla ores are at most 64 blocks large");
        tested.clear();
        tested.resize(rows * layers, 0);
        let mut y_squares = [0.0f64; 64];
        let mut z_squares = [0.0f64; 64];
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
            let y_count = (y_max - y_min + 1).min(64) as usize;
            let z_count = (z_max - z_min + 1).min(64) as usize;
            for (k, square) in y_squares[..y_count].iter_mut().enumerate() {
                let yd = (f64::from(y_min + k as i32) + 0.5 - yy) / r;
                *square = yd * yd;
            }
            for (k, square) in z_squares[..z_count].iter_mut().enumerate() {
                let zd = (f64::from(z_min + k as i32) + 0.5 - zz) / r;
                *square = zd * zd;
            }
            for x in x_min..=x_max {
                let xd = (f64::from(x) + 0.5 - xx) / r;
                if xd * xd >= 1.0 {
                    continue;
                }
                for (k, &y_square) in y_squares[..y_count].iter().enumerate() {
                    let y = y_min + k as i32;
                    let xy = xd * xd + y_square;
                    if xy >= 1.0 || y < self.min_y || y > max_y {
                        continue;
                    }
                    let mut inside = 0u64;
                    for (bit, &z_square) in z_squares[..z_count].iter().enumerate() {
                        inside |= u64::from(xy + z_square < 1.0) << bit;
                    }
                    let shift = (z_min - z_start) as u32;
                    let row = &mut tested[(x - x_start) as usize * layers + (y - y_start) as usize];
                    let mut fresh = (inside << shift) & !*row;
                    *row |= fresh;
                    while fresh != 0 {
                        let z = z_start + fresh.trailing_zeros() as i32;
                        fresh &= fresh - 1;
                        self.try_block(ore, random, [x, y, z]);
                    }
                }
            }
        }
        self.scratch.tested = tested;
        self.scratch.ore_data = data;
    }

    fn try_block(&mut self, ore: &Ore, random: &mut WorldgenRandom, pos: [i32; 3]) {
        let [x, y, z] = pos;
        // Outside the chunk being written the vein is replayed on the neighbours' terrain so the
        // random draws stay in step; its blocks go to the overlay, so a later vein sees them.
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
            self.set_world_block(x, y, z, target.state);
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

fn fancy_tree_shape(total_h: i32, y: i32) -> f32 {
    if (y as f32) < (total_h as f32) * 0.3 {
        return -1.0;
    }
    let half = total_h as f32 / 2.0;
    let d = half - y as f32;
    let r = (half * half - d * d).sqrt();
    if d == 0.0 {
        half * 0.5
    } else if d.abs() >= half {
        0.0
    } else {
        r * 0.5
    }
}

fn dark_oak_skip(
    random: &mut WorldgenRandom,
    dx: i32,
    dy: i32,
    dz: i32,
    rad: i32,
    double_trunk: bool,
) -> bool {
    if dy == 0 && double_trunk && (dx == -rad || dx >= rad) && (dz == -rad || dz >= rad) {
        return true;
    }
    if dy == -1 && !double_trunk {
        dx == rad && dz == rad
    } else if dy == 1 {
        dx + dz > rad * 2 - 2
    } else {
        let _ = random;
        false
    }
}

#[cfg(test)]
mod tests {
    /// Regression: the fancy oak canopy used `(r + 0.5)^2` and grew about 20% too many leaves.
    #[test]
    fn fancy_foliage_rows_are_discs_measured_from_cell_centres() {
        use super::fancy_foliage_skips as skips;
        assert!(!skips(0, 0, 2));
        assert!(!skips(1, 0, 2));
        assert!(skips(1, 1, 2));
        assert!(skips(2, 0, 2));
        assert!(!skips(2, 1, 3));
        assert!(skips(2, 2, 3));
    }

    use super::*;

    /// Regression: features that fail to parse are dropped silently, and `small_basalt_columns`
    /// and `large_basalt_columns` (`stepped_column_cluster`, `height_range` predicate,
    /// `relative_to_sea_level` anchor) did exactly that. Every placed feature of every Nether
    /// biome must load.
    #[test]
    fn every_nether_biome_feature_parses() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../vanilla/26.3/generated/data/minecraft");
        if !root.exists() {
            return;
        }
        for biome in [
            "nether_wastes",
            "crimson_forest",
            "warped_forest",
            "soul_sand_valley",
            "basalt_deltas",
        ] {
            let json = read_json(&root.join(format!("worldgen/biome/{biome}.json"))).unwrap();
            for step in json["features"].as_array().unwrap() {
                for id in step.as_array().unwrap() {
                    let short = id.as_str().unwrap().trim_start_matches("minecraft:");
                    assert!(
                        parse_placed(&root, short).is_some(),
                        "{biome}: {short} does not parse"
                    );
                }
            }
        }
    }

    /// Every placed feature of every biome (all three dimensions) parses. `Features::load_biomes`
    /// drops a feature whose config or modifier is not ported without a trace, so an unported type
    /// only shows up later as a histogram diff or a missing block. This pins the whole data set.
    #[test]
    fn a_memoised_placed_feature_is_the_same_every_time() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../vanilla/26.3/generated/data/minecraft");
        if !root.join("worldgen/placed_feature/pile_hay.json").exists() {
            return;
        }
        let (first_modifiers, first_kind) = parse_placed(&root, "pile_hay").expect("parses");
        let (second_modifiers, second_kind) = parse_placed(&root, "pile_hay").expect("parses");
        assert!(Arc::ptr_eq(&first_modifiers, &second_modifiers));
        assert!(Arc::ptr_eq(&first_kind, &second_kind));
        assert!(parse_placed(&root, "not_a_placed_feature").is_none());
    }

    #[test]
    fn read_json_is_cached_per_path() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../vanilla/26.3/generated/data/minecraft");
        let path = root.join("worldgen/feature/glow_lichen.json");
        if !path.exists() {
            return;
        }
        let first = read_json(&path).expect("glow_lichen is a feature");
        let second = read_json(&path).expect("a cached feature is still read");
        assert_eq!(first, second);
        assert_eq!(first["type"], "minecraft:multiface_growth");
        assert!(
            read_json(&root.join("worldgen/feature/not_a_feature.json")).is_none(),
            "a missing file stays missing"
        );
    }

    #[test]
    fn every_biome_feature_parses() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../vanilla/26.3/generated/data/minecraft");
        if !root.exists() {
            return;
        }
        let biomes = root.join("worldgen/biome");
        let mut checked = 0usize;
        let mut missing = Vec::new();
        for entry in std::fs::read_dir(&biomes).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            let name = path.file_stem().unwrap().to_str().unwrap().to_owned();
            let json = read_json(&path).unwrap();
            for step in json["features"].as_array().unwrap() {
                for id in step.as_array().unwrap() {
                    let short = id.as_str().unwrap().trim_start_matches("minecraft:");
                    if parse_placed(&root, short).is_none() {
                        missing.push(format!("{name}: {short}"));
                    }
                    checked += 1;
                }
            }
        }
        assert!(checked > 1_000, "only {checked} placed features checked");
        // Every feature type the data files use is ported. A new unported type must fail here
        // rather than being dropped silently by `load_biomes`.
        missing.sort();
        assert!(missing.is_empty(), "unparsed placed features: {missing:?}");
    }

    /// The four placed features that were still unported on 2026-12-05: huge mushrooms,
    /// `waterlogged_vegetation_patch` and the coral tree/claw pair.
    #[test]
    fn the_last_unported_biome_features_parse() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../vanilla/26.3/generated/data/minecraft");
        if !root.exists() {
            return;
        }
        for name in [
            "huge_red_mushroom",
            "huge_brown_mushroom",
            "clay_pool_with_dripleaves",
            "clay_with_dripleaves",
        ] {
            let path = root.join(format!("worldgen/feature/{name}.json"));
            let Some(json) = read_json(&path) else {
                continue;
            };
            assert!(parse_kind(&root, &json).is_some(), "{name} does not parse");
        }
        for name in [
            "mushroom_island_vegetation",
            "dark_forest_vegetation",
            "lush_caves_clay",
            "warm_ocean_vegetation",
        ] {
            let path = root.join(format!("worldgen/placed_feature/{name}.json"));
            if !path.exists() {
                continue;
            }
            assert!(parse_placed(&root, name).is_some(), "{name} does not parse");
        }
    }

    #[test]
    fn sea_level_anchor_is_32_in_the_nether_and_63_elsewhere() {
        assert_eq!(Anchor::RelativeToSeaLevel(0).resolve(0, 128), 32);
        assert_eq!(Anchor::RelativeToSeaLevel(2).resolve(-64, 384), 65);
    }

    /// `BlockPos.withinManhattan` yields each depth by x, a cell then its z mirror.
    #[test]
    fn manhattan_walk_matches_the_block_pos_iterator() {
        let walk = manhattan_offsets(1, 1);
        assert_eq!(walk[..5], [[0, 0], [-1, 0], [0, 1], [0, -1], [1, 0]]);
        assert_eq!(walk.len(), 9);
        // Every cell of the 5x3 box is visited exactly once.
        let walk = manhattan_offsets(2, 1);
        assert_eq!(walk.len(), 15);
        assert!(walk.iter().all(|[x, z]| x.abs() <= 2 && z.abs() <= 1));
        assert!(
            walk.windows(2)
                .all(|w| w[0][0].abs() + w[0][1].abs() <= w[1][0].abs() + w[1][1].abs())
        );
    }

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

    /// `BlockColumnFeature` probes its `allowed_placement` from the cell *above* the origin, so a
    /// kelp column overwrites the plant an earlier seagrass feature left at its origin.
    #[test]
    fn block_column_probes_from_above_its_origin_and_overwrites_a_plant() {
        let water = ferrite_data::blocks::default_state("minecraft:water").unwrap();
        let stone = ferrite_data::blocks::default_state("minecraft:stone").unwrap();
        let seagrass = ferrite_data::blocks::default_state("minecraft:seagrass").unwrap();
        let kelp_plant = ferrite_data::blocks::default_state("minecraft:kelp_plant").unwrap();
        let kelp = ferrite_data::blocks::default_state("minecraft:kelp").unwrap();

        struct WaterHost(u16, u16);
        impl Host for WaterHost {
            fn ocean_floor(&self, _: (i32, i32), _: i32, _: i32) -> i32 {
                9
            }
            fn block(&self, _: i32, y: i32, _: i32) -> Option<u16> {
                Some(if y < 10 { self.0 } else { self.1 })
            }
            fn biome(&self, _: i32, _: i32, _: i32) -> String {
                "minecraft:ocean".to_owned()
            }
        }

        let mut blocks = vec![water; 32 * 256];
        for col in 0..256usize {
            blocks[9 * 256 + col] = stone;
        }
        // The seagrass feature runs first (`seagrass_deep` precedes `kelp_cold` in the biome) and
        // already occupies the kelp column's origin cell.
        blocks[10 * 256 + 8 * 16 + 8] = seagrass;
        let host = WaterHost(stone, water);
        let mut scratch = Scratch::default();
        let mut world = World {
            seed: 777,
            chunk: (0, 0),
            origin: (0, 0),
            min_y: 0,
            depth: 32,
            blocks: &mut blocks,
            host: &host,
            frozen: None,
            scratch: &mut scratch,
            climates: &HashMap::new(),
            overlay: &mut FxMap::default(),
        };
        let water_set = HashSet::from(["minecraft:water".to_owned()]);
        let column = BlockColumn {
            direction: 1,
            allowed_placement: Predicate::AllOf(vec![
                Predicate::Blocks(water_set.clone(), [0, 0, 0]),
                Predicate::Blocks(water_set, [0, 1, 0]),
            ]),
            prioritize_tip: true,
            layers: vec![
                BlockColumnLayer {
                    height: IntProvider::Constant(2),
                    state: StateProvider::Simple(kelp_plant),
                },
                BlockColumnLayer {
                    height: IntProvider::Constant(1),
                    state: StateProvider::Simple(kelp),
                },
            ],
        };
        let mut random = WorldgenRandom::new(42);
        world.place_block_column(&column, &mut random, [8, 10, 8]);
        let at = |y: i32| ferrite_data::blocks::state(blocks[y as usize * 256 + 8 * 16 + 8]);
        assert_eq!(at(10).map(|(name, _)| name), Some("minecraft:kelp_plant"));
        assert_eq!(at(11).map(|(name, _)| name), Some("minecraft:kelp_plant"));
        assert_eq!(at(12).map(|(name, _)| name), Some("minecraft:kelp"));
    }

    /// The huge red/brown mushrooms were the last two unported types: the config parses and a
    /// tree grows a stem and cap on `substrate_overworld` without writing below its base.
    #[test]
    fn huge_mushrooms_grow_a_stem_and_cap_on_grass() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../vanilla/26.3/generated/data/minecraft");
        if !root.exists() {
            return;
        }
        let air = ferrite_data::blocks::default_state("minecraft:air").unwrap();
        let grass = ferrite_data::blocks::default_state("minecraft:grass_block").unwrap();

        struct FlatHost(u16, u16);
        impl Host for FlatHost {
            fn ocean_floor(&self, _: (i32, i32), _: i32, _: i32) -> i32 {
                10
            }
            fn block(&self, _: i32, y: i32, _: i32) -> Option<u16> {
                Some(if y < 10 { self.0 } else { self.1 })
            }
            fn biome(&self, _: i32, _: i32, _: i32) -> String {
                "minecraft:forest".to_owned()
            }
        }

        for name in ["huge_red_mushroom", "huge_brown_mushroom"] {
            let json = read_json(&root.join(format!("worldgen/feature/{name}.json"))).unwrap();
            let Some(Kind::HugeMushroom(mushroom)) = parse_kind(&root, &json) else {
                panic!("{name} does not parse");
            };
            let mut blocks = vec![air; 32 * 256];
            for column in 0..256 {
                blocks[9 * 256 + column] = grass;
            }
            let host = FlatHost(grass, air);
            let mut scratch = Scratch::default();
            let mut world = World {
                seed: 42,
                chunk: (0, 0),
                origin: (0, 0),
                min_y: 0,
                depth: 32,
                blocks: &mut blocks,
                host: &host,
                frozen: None,
                scratch: &mut scratch,
                climates: &HashMap::new(),
                overlay: &mut FxMap::default(),
            };
            let mut random = WorldgenRandom::new(7);
            assert!(
                world.place_huge_mushroom(&mushroom, &mut random, [8, 10, 8]),
                "{name} did not place"
            );
            assert_eq!(
                ferrite_data::blocks::state(world.blocks[10 * 256 + 8 * 16 + 8])
                    .map(|(block, _)| block),
                Some("minecraft:mushroom_stem"),
                "{name} trunk"
            );
            let cap_name = if mushroom.red {
                "minecraft:red_mushroom_block"
            } else {
                "minecraft:brown_mushroom_block"
            };
            let cap_cells = world.blocks[10 * 256..]
                .iter()
                .filter(|&&state| {
                    ferrite_data::blocks::state(state).is_some_and(|(n, _)| n == cap_name)
                })
                .count();
            assert!(cap_cells > 5, "{name} cap has {cap_cells} cells");
            assert!(
                world.blocks[..9 * 256].iter().all(|&state| state == air),
                "{name} wrote below its base"
            );
        }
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
                .all(|e| matches!(&*e.kind, Kind::Spring(_)))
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
            |e| matches!(&*e.kind, Kind::Geode(g) if g.outer_wall_distance == (4, 6)
                    && g.distribution_points == (3, 4))
        ));
        let icebergs = step
            .entries
            .iter()
            .filter(|e| matches!(&*e.kind, Kind::Iceberg(_)))
            .count();
        assert_eq!(icebergs, 2, "iceberg_packed and iceberg_blue");
    }

    #[test]
    fn a_geode_writes_across_a_chunk_border_and_respects_cannot_replace() {
        let stone = ferrite_data::blocks::default_state("minecraft:stone").unwrap();
        let bedrock = ferrite_data::blocks::default_state("minecraft:bedrock").unwrap();
        let amethyst = ferrite_data::blocks::default_state("minecraft:amethyst_block").unwrap();

        struct BorderHost(u16);
        impl Host for BorderHost {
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

        let geode = |cannot_replace: Vec<bool>| Geode {
            filling: stone,
            inner: amethyst,
            alternate_inner: amethyst,
            middle: stone,
            outer: stone,
            inner_placements: Vec::new(),
            invalid_blocks: Arc::new(Vec::new()),
            cannot_replace: Arc::new(cannot_replace),
            layers: [1.7, 2.2, 3.2, 4.2],
            crack_chance: 1.0,
            base_crack_size: 2.0,
            crack_point_offset: 2,
            use_alternate_layer0_chance: 0.0,
            use_potential_placements_chance: 0.35,
            placements_require_layer0_alternate: true,
            outer_wall_distance: (4, 5),
            distribution_points: (3, 4),
            point_offset: (1, 2),
            min_gen_offset: -16,
            max_gen_offset: 16,
            noise_multiplier: 0.05,
            invalid_blocks_threshold: 1,
        };

        // A layer cell of a neighbour's geode lies outside this chunk; vanilla writes it through
        // `WorldGenLevel.setBlock`, so later steps of the same feature pass observe it.
        let mut blocks = vec![stone; 16 * 32];
        let host = BorderHost(stone);
        let mut scratch = Scratch::default();
        let mut overlay = FxMap::default();
        let mut world = World {
            seed: 1,
            chunk: (0, 0),
            origin: (0, 0),
            min_y: 0,
            depth: 32,
            blocks: &mut blocks,
            host: &host,
            frozen: None,
            scratch: &mut scratch,
            climates: &HashMap::new(),
            overlay: &mut overlay,
        };
        let g = geode(Vec::new());
        world.geode_set(&g, [16, 5, 5], amethyst);
        assert_eq!(world.block_at(16, 5, 5), Some(amethyst));
        assert_eq!(overlay.get(&[16, 5, 5]), Some(&amethyst));
        assert!(blocks.iter().all(|&b| b == stone), "own chunk untouched");

        // A block in `#features_cannot_replace` keeps its state across the border too.
        let mut cannot = vec![false; usize::from(bedrock) + 1];
        cannot[usize::from(bedrock)] = true;
        let host = BorderHost(bedrock);
        let mut overlay = FxMap::default();
        let mut world = World {
            seed: 1,
            chunk: (0, 0),
            origin: (0, 0),
            min_y: 0,
            depth: 32,
            blocks: &mut blocks,
            host: &host,
            frozen: None,
            scratch: &mut scratch,
            climates: &HashMap::new(),
            overlay: &mut overlay,
        };
        world.geode_set(&geode(cannot), [16, 5, 5], amethyst);
        assert!(overlay.is_empty());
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
            frozen: None,
            scratch: &mut scratch,
            climates: &HashMap::new(),
            overlay: &mut FxMap::default(),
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
    fn sulfur_pool_loads_both_sequence_steps_and_the_spike_features_parse() {
        let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vanilla/26.3/generated");
        let root = data.join("data/minecraft");
        let report = data.join("reports/biome_parameters/minecraft/overworld.json");
        if !report.exists() {
            return;
        }
        let lakes = Features::load(&root, &report, LAKES_STEP).expect("lakes step loads");
        let pool = lakes
            .entries
            .iter()
            .find_map(|e| match &*e.kind {
                Kind::Sequence(subs) => Some(subs),
                _ => None,
            })
            .expect("sulfur_pool is a sequence");
        assert_eq!(pool.len(), 2, "lake then the wet potent_sulfur block");
        assert!(matches!(pool[0].kind, Kind::Lake(_)));
        assert!(matches!(pool[1].kind, Kind::SimpleBlock(_)));
        let underground = Features::load(&root, &report, UNDERGROUND_DECORATION_STEP)
            .expect("underground decoration loads");
        let speleothems = underground
            .entries
            .iter()
            .filter(|e| matches!(&*e.kind, Kind::SpeleothemCluster(_)))
            .count();
        assert!(
            speleothems >= 2,
            "dripstone_cluster and sulfur_spike_cluster"
        );
        let selectors = underground
            .entries
            .iter()
            .filter(|e| match &*e.kind {
                Kind::SimpleRandomSelector(list) => {
                    list.iter().all(|s| matches!(s.kind, Kind::Speleothem(_)))
                }
                _ => false,
            })
            .count();
        assert!(selectors >= 2, "pointed_dripstone and sulfur_spike");
    }

    /// A dungeon on a chunk border is placed by the chunk it starts in and replayed by its
    /// neighbour: both must see the room carved on the other side, so the chests land on the same
    /// cells (the replay used to read the uncarved terrain beyond the border).
    #[test]
    fn monster_room_chests_agree_across_a_chunk_border() {
        let stone = ferrite_data::blocks::default_state("minecraft:stone").unwrap();
        let air = ferrite_data::blocks::default_state("minecraft:air").unwrap();
        let chest = ferrite_data::blocks::default_state("minecraft:chest").unwrap();
        // Stone everywhere, with one air tunnel (the room's opening) west of the room.
        struct TunnelHost(u16, u16);
        impl Host for TunnelHost {
            fn ocean_floor(&self, _: (i32, i32), _: i32, _: i32) -> i32 {
                8
            }
            fn block(&self, x: i32, y: i32, z: i32) -> Option<u16> {
                let tunnel = z == 8 && (1..=2).contains(&y) && (10..=14).contains(&x);
                Some(if tunnel { self.1 } else { self.0 })
            }
            fn biome(&self, _: i32, _: i32, _: i32) -> String {
                "minecraft:plains".to_owned()
            }
        }
        let host = TunnelHost(stone, air);
        let chests_seen_from = |chunk: (i32, i32), seed: u64| -> BTreeSet<[i32; 3]> {
            let mut blocks = vec![stone; 8 * 256];
            for y in 0..8 {
                for z in 0..16 {
                    for x in 0..16 {
                        blocks[y * 256 + z * 16 + x] = host
                            .block(chunk.0 * 16 + x as i32, y as i32, chunk.1 * 16 + z as i32)
                            .unwrap();
                    }
                }
            }
            let mut overlay = FxMap::default();
            let mut scratch = Scratch::default();
            let mut world = World {
                seed,
                chunk,
                origin: (1, 0),
                min_y: 0,
                depth: 8,
                blocks: &mut blocks,
                host: &host,
                frozen: None,
                scratch: &mut scratch,
                climates: &HashMap::new(),
                overlay: &mut overlay,
            };
            let mut rng = WorldgenRandom::new(seed);
            world.place_monster_room(&mut rng, [16, 1, 8]);
            let mut found = BTreeSet::new();
            for (i, &b) in blocks.iter().enumerate() {
                if b == chest {
                    found.insert([
                        chunk.0 * 16 + (i % 16) as i32,
                        (i / 256) as i32,
                        chunk.1 * 16 + (i / 16 % 16) as i32,
                    ]);
                }
            }
            found.extend(
                overlay
                    .iter()
                    .filter(|&(_, &b)| b == chest)
                    .map(|(p, _)| *p),
            );
            found
        };
        let mut with_chests = 0;
        for seed in 0..40 {
            let replayed = chests_seen_from((0, 0), seed);
            let own = chests_seen_from((1, 0), seed);
            assert_eq!(replayed, own, "seed {seed}");
            with_chests += usize::from(!own.is_empty());
        }
        assert!(with_chests > 0, "no seed produced a room with chests");
    }

    /// A vein that reaches into the neighbouring chunk leaves its blocks in the overlay, so a
    /// later vein replayed there does not draw for cells that are already ore (vanilla's
    /// `OreFeature` only draws for cells that still match a target).
    #[test]
    fn a_vein_across_a_chunk_border_is_visible_to_later_veins() {
        let stone = ferrite_data::blocks::default_state("minecraft:stone").unwrap();
        let gravel = ferrite_data::blocks::default_state("minecraft:gravel").unwrap();
        struct StoneHost(u16);
        impl Host for StoneHost {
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
        let ore = Ore {
            size: 33,
            discard: 0.0,
            targets: vec![Target {
                state: gravel,
                rule: Rule::Block("minecraft:stone".to_owned()),
            }],
        };
        let host = StoneHost(stone);
        let mut blocks = vec![stone; 16 * 256];
        let mut overlay = FxMap::default();
        let mut scratch = Scratch::default();
        let mut world = World {
            seed: 777,
            chunk: (0, 0),
            origin: (-1, 0),
            min_y: 0,
            depth: 16,
            blocks: &mut blocks,
            host: &host,
            frozen: None,
            scratch: &mut scratch,
            climates: &HashMap::new(),
            overlay: &mut overlay,
        };
        // The vein starts on the western edge of this chunk, so part of it lies in chunk (-1, 0).
        world.place_ore(&ore, &mut WorldgenRandom::new(5), [1, 8, 8]);
        assert!(
            overlay.iter().any(|(p, &b)| p[0] < 0 && b == gravel),
            "the part of the vein beyond the chunk border was dropped"
        );
        assert!(
            blocks.contains(&gravel),
            "the part inside the chunk is written"
        );
    }

    struct VoidHost;
    impl Host for VoidHost {
        fn ocean_floor(&self, _: (i32, i32), _: i32, _: i32) -> i32 {
            0
        }
        fn block(&self, _: i32, _: i32, _: i32) -> Option<u16> {
            None
        }
        fn biome(&self, _: i32, _: i32, _: i32) -> String {
            "minecraft:plains".to_owned()
        }
    }

    /// A 16x16 chunk, `depth` tall, with a floor and a ceiling of `solid` around a cave of air.
    fn cave_blocks(depth: i32, floor: i32, ceiling: i32, solid: u16, air: u16) -> Vec<u16> {
        let mut blocks = vec![air; depth as usize * 256];
        for y in 0..depth {
            if y <= floor || y >= ceiling {
                for cell in 0..256 {
                    blocks[y as usize * 256 + cell] = solid;
                }
            }
        }
        blocks
    }

    fn spike_count(blocks: &[u16]) -> usize {
        blocks
            .iter()
            .filter(|&&b| {
                ferrite_data::blocks::state(b).is_some_and(|(n, _)| n == "minecraft:sulfur_spike")
            })
            .count()
    }

    #[test]
    fn clamped_normal_providers_parse_and_gaussians_pair_like_marsaglia() {
        let offset = serde_json::json!({
            "type": "minecraft:offset",
            "x": {"type": "minecraft:clamped_normal", "deviation": 3.0, "max_inclusive": 10,
                  "mean": 0.0, "min_inclusive": -10},
            "y": {"type": "minecraft:clamped_normal", "deviation": 0.6, "max_inclusive": 2,
                  "mean": 0.0, "min_inclusive": -2}
        });
        let Some(Modifier::Offset([x, y, z])) = modifier(&offset) else {
            panic!("clamped_normal offsets must parse");
        };
        assert_eq!(z, IntProvider::Constant(0));
        let mut random = WorldgenRandom::new(5);
        let mut seen_nonzero = false;
        for _ in 0..500 {
            let (a, b) = (x.sample(&mut random), y.sample(&mut random));
            assert!((-10..=10).contains(&a) && (-2..=2).contains(&b));
            seen_nonzero |= a != 0;
        }
        assert!(seen_nonzero);

        // The second value of a polar pair is cached and draws no randomness.
        let mut a = WorldgenRandom::new(99);
        let mut b = WorldgenRandom::new(99);
        let (d, e) = loop {
            let d = 2.0 * b.next_f64() - 1.0;
            let e = 2.0 * b.next_f64() - 1.0;
            if (0.0..1.0).contains(&(d * d + e * e)) && d * d + e * e != 0.0 {
                break (d, e);
            }
        };
        let f = d * d + e * e;
        let g = (-2.0 * f.ln() / f).sqrt();
        assert_eq!(a.next_gaussian(), d * g);
        assert_eq!(a.next_gaussian(), e * g);
        assert_eq!(a.next_f64(), b.next_f64());
    }

    #[test]
    fn a_full_block_such_as_potent_sulfur_survives_without_a_plant_support() {
        let air = ferrite_data::blocks::default_state("minecraft:air").unwrap();
        let potent = ferrite_data::blocks::state_id(
            "minecraft:potent_sulfur",
            &[("potent_sulfur_state", "wet")],
        )
        .unwrap();
        let mut blocks = vec![air; 16 * 256];
        let host = VoidHost;
        let mut scratch = Scratch::default();
        let mut world = World {
            seed: 1,
            chunk: (0, 0),
            origin: (0, 0),
            min_y: 0,
            depth: 16,
            blocks: &mut blocks,
            host: &host,
            frozen: None,
            scratch: &mut scratch,
            climates: &HashMap::new(),
            overlay: &mut FxMap::default(),
        };
        let mut random = WorldgenRandom::new(1);
        world.place_simple_block(&StateProvider::Simple(potent), &mut random, [4, 8, 4]);
        assert_eq!(blocks[8 * 256 + 4 * 16 + 4], potent);
    }

    #[test]
    fn the_speleothem_feature_grows_a_spike_on_a_sulfur_floor_and_ceiling() {
        let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vanilla/26.3/generated");
        let root = data.join("data/minecraft");
        let Some(feature) = read_json(&root.join("worldgen/feature/sulfur_spike.json")) else {
            return;
        };
        let Some(Kind::SimpleRandomSelector(list)) = parse_kind(&root, &feature) else {
            panic!("sulfur_spike is a simple_random_selector of speleothems");
        };
        assert_eq!(list.len(), 2);
        let Kind::Speleothem(cfg) = &list[0].kind else {
            panic!("speleothem");
        };
        let sulfur = ferrite_data::blocks::default_state("minecraft:sulfur").unwrap();
        let air = ferrite_data::blocks::default_state("minecraft:air").unwrap();
        let host = VoidHost;
        for (origin_y, direction) in [(11, "up"), (14, "down")] {
            let mut blocks = cave_blocks(16, 10, 15, sulfur, air);
            let mut scratch = Scratch::default();
            let mut world = World {
                seed: 1,
                chunk: (0, 0),
                origin: (0, 0),
                min_y: 0,
                depth: 16,
                blocks: &mut blocks,
                host: &host,
                frozen: None,
                scratch: &mut scratch,
                climates: &HashMap::new(),
                overlay: &mut FxMap::default(),
            };
            // Only one neighbour is a base block, so the tip direction is fixed.
            let mut random = WorldgenRandom::new(7);
            world.place_speleothem(cfg, &mut random, [8, origin_y, 8]);
            let at = origin_y as usize * 256 + 8 * 16 + 8;
            let (name, props) = ferrite_data::blocks::state(blocks[at]).unwrap();
            assert_eq!(name, "minecraft:sulfur_spike");
            assert!(
                props
                    .iter()
                    .any(|(k, v)| *k == "vertical_direction" && *v == direction),
                "{props:?}"
            );
        }
    }

    #[test]
    fn the_sulfur_spike_cluster_is_deterministic_and_only_grows_on_sulfur() {
        let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vanilla/26.3/generated");
        let root = data.join("data/minecraft");
        let Some(feature) = read_json(&root.join("worldgen/feature/sulfur_spike_cluster.json"))
        else {
            return;
        };
        let Some(Kind::SpeleothemCluster(cfg)) = parse_kind(&root, &feature) else {
            panic!("sulfur_spike_cluster is a speleothem_cluster");
        };
        assert_eq!(cfg.density, FloatProvider::Uniform(0.3, 0.7));
        assert_eq!(cfg.wetness, FloatProvider::Constant(0.0));
        let sulfur = ferrite_data::blocks::default_state("minecraft:sulfur").unwrap();
        let air = ferrite_data::blocks::default_state("minecraft:air").unwrap();
        let host = VoidHost;
        let run = || {
            let mut blocks = cave_blocks(24, 7, 20, sulfur, air);
            let mut scratch = Scratch::default();
            let mut overlay = FxMap::default();
            let mut world = World {
                seed: 1,
                chunk: (0, 0),
                origin: (0, 0),
                min_y: 0,
                depth: 24,
                blocks: &mut blocks,
                host: &host,
                frozen: None,
                scratch: &mut scratch,
                climates: &HashMap::new(),
                overlay: &mut overlay,
            };
            let mut random = WorldgenRandom::new(3);
            world.place_speleothem_cluster(&cfg, &mut random, [8, 12, 8]);
            blocks
        };
        let blocks = run();
        assert_eq!(blocks, run());
        assert!(spike_count(&blocks) > 0, "the cluster grows spikes");
        // Every spike sits on a sulfur block or another spike along its growth axis.
        for y in 1..23usize {
            for cell in 0..256usize {
                let Some((name, props)) = ferrite_data::blocks::state(blocks[y * 256 + cell])
                else {
                    continue;
                };
                if name != "minecraft:sulfur_spike" {
                    continue;
                }
                let up = props
                    .iter()
                    .any(|(k, v)| *k == "vertical_direction" && *v == "up");
                let behind = blocks[(if up { y - 1 } else { y + 1 }) * 256 + cell];
                let behind_name = ferrite_data::blocks::state(behind).unwrap().0;
                assert!(
                    matches!(behind_name, "minecraft:sulfur" | "minecraft:sulfur_spike"),
                    "{behind_name} behind a spike"
                );
            }
        }
    }

    #[test]
    fn neighbour_decorations_replay_column_by_column_like_vanilla() {
        let order: Vec<_> = replay_order((1, 1)).collect();
        assert_eq!(
            order,
            [
                (0, 0),
                (0, 1),
                (0, 2),
                (1, 0),
                (1, 1),
                (1, 2),
                (2, 0),
                (2, 1),
                (2, 2)
            ]
        );
    }

    #[test]
    fn glow_lichen_grows_on_the_faces_of_allowed_blocks_and_spreads() {
        let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vanilla/26.3/generated");
        let root = data.join("data/minecraft");
        let Some(feature) = read_json(&root.join("worldgen/feature/glow_lichen.json")) else {
            return;
        };
        let Some(Kind::MultifaceGrowth(cfg)) = parse_kind(&root, &feature) else {
            panic!("glow_lichen is a multiface_growth");
        };
        let stone = ferrite_data::blocks::default_state("minecraft:stone").unwrap();
        let air = ferrite_data::blocks::default_state("minecraft:air").unwrap();
        let host = VoidHost;
        let run = |seed: u64| {
            let mut blocks = cave_blocks(16, 4, 12, stone, air);
            let mut scratch = Scratch::default();
            let mut overlay = FxMap::default();
            let mut world = World {
                seed: 1,
                chunk: (0, 0),
                origin: (0, 0),
                min_y: 0,
                depth: 16,
                blocks: &mut blocks,
                host: &host,
                frozen: None,
                scratch: &mut scratch,
                climates: &HashMap::new(),
                overlay: &mut overlay,
            };
            let mut random = WorldgenRandom::new(seed);
            for _ in 0..40 {
                world.place_multiface_growth(&cfg, &mut random, [8, 11, 8]);
            }
            blocks
        };
        let blocks = run(11);
        assert_eq!(blocks, run(11), "deterministic");
        let lichen: Vec<usize> = (0..blocks.len())
            .filter(|&i| {
                ferrite_data::blocks::state(blocks[i])
                    .is_some_and(|(n, _)| n == "minecraft:glow_lichen")
            })
            .collect();
        assert!(!lichen.is_empty(), "lichen grows on the cave walls");
        let (floor_min, ceil_max) = (4usize, 12usize);
        for &i in &lichen {
            let y = i / 256;
            assert!(y > floor_min && y < ceil_max, "lichen only inside the cave");
            let (_, props) = ferrite_data::blocks::state(blocks[i]).unwrap();
            // `can_place_on_floor` is false, so the `down` face is never set.
            assert!(
                !props.iter().any(|(k, v)| *k == "down" && *v == "true"),
                "{props:?}"
            );
            assert!(
                props
                    .iter()
                    .any(|(k, v)| *k != "waterlogged" && *v == "true")
            );
        }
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
            4,
            "lake_lava_underground, lake_lava_surface, rooted_sulfur_spring, sulfur_pool"
        );
        assert_eq!(
            lakes
                .entries
                .iter()
                .filter(|e| matches!(&*e.kind, Kind::Lake(_)))
                .count(),
            2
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
            frozen: None,
            scratch: &mut scratch,
            climates: &HashMap::new(),
            overlay: &mut FxMap::default(),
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
            frozen: None,
            scratch: &mut scratch,
            climates: &HashMap::new(),
            overlay: &mut FxMap::default(),
        };
        let mut rng2 = WorldgenRandom::new(42);
        world2.place_lake(&cfg, &mut rng2, [8, 16, 8]);
        assert_eq!(blocks_water.iter().filter(|&&b| b == lava).count(), 0);
    }

    #[test]
    fn the_vegetal_decoration_step_loads_grass_flowers_and_patches() {
        let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vanilla/26.3/generated");
        let root = data.join("data/minecraft");
        let report = data.join("reports/biome_parameters/minecraft/overworld.json");
        if !report.exists() {
            return;
        }
        let veg =
            Features::load(&root, &report, VEGETAL_DECORATION_STEP).expect("vegetation step loads");
        assert!(
            veg.entries.len() >= 45,
            "expected >=45 vegetation features, got {}",
            veg.entries.len()
        );
        assert!(veg.entries.windows(2).all(|w| w[0].index < w[1].index));
    }

    /// `OCEAN_FLOOR_WG`/`WORLD_SURFACE_WG` are frozen before the `FEATURES` status
    /// (`ProtoChunk.setBlockState` only tracks the heightmaps of the persisted status's
    /// `heightmapsAfter`, which is `FINAL_HEIGHTMAPS` from `TERRAIN` on), while the same heightmaps
    /// without `_WG` keep following the blocks features write. Reading live blocks for both made a
    /// village path or tree move every later patch of grass and desynced the histogram.
    #[test]
    fn worldgen_heightmaps_stay_frozen_while_live_heightmaps_follow_feature_blocks() {
        let air = ferrite_data::blocks::default_state("minecraft:air").unwrap();
        let grass = ferrite_data::blocks::default_state("minecraft:grass_block").unwrap();
        let stone = ferrite_data::blocks::default_state("minecraft:stone").unwrap();

        struct FlatHost(u16, u16);
        impl Host for FlatHost {
            fn ocean_floor(&self, _: (i32, i32), _: i32, _: i32) -> i32 {
                10
            }
            fn block(&self, _: i32, y: i32, _: i32) -> Option<u16> {
                Some(if y < 10 { self.0 } else { self.1 })
            }
            fn biome(&self, _: i32, _: i32, _: i32) -> String {
                "minecraft:plains".to_owned()
            }
        }

        let mut blocks = vec![air; 32 * 256];
        for col in 0..256usize {
            blocks[9 * 256 + col] = grass;
        }
        // A feature wrote above the terrain after the heightmaps were taken.
        blocks[19 * 256 + 8 * 16 + 8] = stone;
        let frozen = WorldgenHeights {
            ocean_floor: [10; 256],
            world_surface: [10; 256],
        };
        let host = FlatHost(grass, air);
        let mut scratch = Scratch::default();
        let mut overlay = FxMap::default();
        overlay.insert([40, 19, 40], stone);
        let world = World {
            seed: 777,
            chunk: (0, 0),
            origin: (0, 0),
            min_y: 0,
            depth: 32,
            blocks: &mut blocks,
            host: &host,
            frozen: Some(&frozen),
            scratch: &mut scratch,
            climates: &HashMap::new(),
            overlay: &mut overlay,
        };
        assert_eq!(world.heightmap_at(HeightmapKind::WorldSurfaceWg, 8, 8), 10);
        assert_eq!(world.heightmap_at(HeightmapKind::OceanFloorWg, 8, 8), 10);
        assert_eq!(world.heightmap_at(HeightmapKind::WorldSurface, 8, 8), 20);
        assert_eq!(world.heightmap_at(HeightmapKind::OceanFloor, 8, 8), 20);
        // A neighbour's `_WG` heightmap is its bare terrain: feature writes kept in the overlay
        // must not raise it, while its live heightmap does see them.
        assert_eq!(
            world.heightmap_at(HeightmapKind::WorldSurfaceWg, 40, 40),
            10
        );
        assert_eq!(world.heightmap_at(HeightmapKind::WorldSurface, 40, 40), 20);
    }

    #[test]
    fn simple_block_places_single_and_double_plants_on_grass() {
        let air = ferrite_data::blocks::default_state("minecraft:air").unwrap();
        let grass = ferrite_data::blocks::default_state("minecraft:grass_block").unwrap();
        let short_grass = ferrite_data::blocks::default_state("minecraft:short_grass").unwrap();
        let tall_grass = ferrite_data::blocks::default_state("minecraft:tall_grass").unwrap();

        struct FlatHost(u16, u16);
        impl Host for FlatHost {
            fn ocean_floor(&self, _: (i32, i32), _: i32, _: i32) -> i32 {
                10
            }
            fn block(&self, _: i32, y: i32, _: i32) -> Option<u16> {
                Some(if y < 10 { self.0 } else { self.1 })
            }
            fn biome(&self, _: i32, _: i32, _: i32) -> String {
                "minecraft:plains".to_owned()
            }
        }

        let mut blocks = vec![air; 32 * 256];
        for col in 0..256usize {
            blocks[9 * 256 + col] = grass;
        }
        let host = FlatHost(grass, air);
        let mut scratch = Scratch::default();
        let mut world = World {
            seed: 777,
            chunk: (0, 0),
            origin: (0, 0),
            min_y: 0,
            depth: 32,
            blocks: &mut blocks,
            host: &host,
            frozen: None,
            scratch: &mut scratch,
            climates: &HashMap::new(),
            overlay: &mut FxMap::default(),
        };
        let mut rng = WorldgenRandom::new(1);
        world.place_simple_block(&StateProvider::Simple(short_grass), &mut rng, [4, 10, 4]);
        assert_eq!(world.blocks[10 * 256 + 4 * 16 + 4], short_grass);

        world.place_simple_block(&StateProvider::Simple(tall_grass), &mut rng, [6, 10, 6]);
        let lower = world.blocks[10 * 256 + 6 * 16 + 6];
        let upper = world.blocks[11 * 256 + 6 * 16 + 6];
        assert_eq!(
            ferrite_data::blocks::state(lower).map(|(n, _)| n),
            Some("minecraft:tall_grass")
        );
        assert!(
            ferrite_data::blocks::state(upper)
                .is_some_and(|(n, p)| n == "minecraft:tall_grass" && p.contains(&("half", "upper")))
        );

        // Must not survive floating in air.
        world.place_simple_block(&StateProvider::Simple(short_grass), &mut rng, [8, 15, 8]);
        assert_eq!(world.blocks[15 * 256 + 8 * 16 + 8], air);
    }

    #[test]
    fn tree_features_parse_and_place_oak_spruce_and_fancy_oak() {
        let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vanilla/26.3/generated");
        let root = data.join("data/minecraft");
        if !root.exists() {
            return;
        }
        let air = ferrite_data::blocks::default_state("minecraft:air").unwrap();
        let grass = ferrite_data::blocks::default_state("minecraft:grass_block").unwrap();

        struct FlatHost(u16, u16);
        impl Host for FlatHost {
            fn ocean_floor(&self, _: (i32, i32), _: i32, _: i32) -> i32 {
                10
            }
            fn block(&self, _: i32, y: i32, _: i32) -> Option<u16> {
                Some(if y < 10 { self.0 } else { self.1 })
            }
            fn biome(&self, _: i32, _: i32, _: i32) -> String {
                "minecraft:forest".to_owned()
            }
        }

        for (name, log_name, leaf_name) in [
            ("oak", "minecraft:oak_log", "minecraft:oak_leaves"),
            ("birch", "minecraft:birch_log", "minecraft:birch_leaves"),
            ("spruce", "minecraft:spruce_log", "minecraft:spruce_leaves"),
            ("fancy_oak", "minecraft:oak_log", "minecraft:oak_leaves"),
            ("cherry", "minecraft:cherry_log", "minecraft:cherry_leaves"),
            (
                "azalea_tree",
                "minecraft:oak_log",
                "minecraft:azalea_leaves",
            ),
            ("acacia", "minecraft:acacia_log", "minecraft:acacia_leaves"),
            (
                "dark_oak",
                "minecraft:dark_oak_log",
                "minecraft:dark_oak_leaves",
            ),
            (
                "mega_jungle_tree",
                "minecraft:jungle_log",
                "minecraft:jungle_leaves",
            ),
            (
                "yellow_poplar_leaf_litter",
                "minecraft:poplar_log",
                "minecraft:yellow_poplar_leaves",
            ),
        ] {
            let json = read_json(&root.join(format!("worldgen/feature/{name}.json"))).unwrap();
            let Some(Kind::Tree(tree)) = parse_kind(&root, &json) else {
                panic!("expected Tree for {name}");
            };
            let mut blocks = vec![air; 48 * 256];
            for col in 0..256usize {
                blocks[9 * 256 + col] = grass;
            }
            let host = FlatHost(grass, air);
            let mut scratch = Scratch::default();
            let mut world = World {
                seed: 777,
                chunk: (0, 0),
                origin: (0, 0),
                min_y: 0,
                depth: 48,
                blocks: &mut blocks,
                host: &host,
                frozen: None,
                scratch: &mut scratch,
                climates: &HashMap::new(),
                overlay: &mut FxMap::default(),
            };
            let mut rng = WorldgenRandom::new(99);
            world.place_tree(&tree, &mut rng, [8, 10, 8]);
            let logs = blocks
                .iter()
                .filter(|&&b| ferrite_data::blocks::state(b).is_some_and(|(n, _)| n == log_name))
                .count();
            let leaves = blocks
                .iter()
                .filter(|&&b| ferrite_data::blocks::state(b).is_some_and(|(n, _)| n == leaf_name))
                .count();
            assert!(logs >= 4, "{name}: expected >=4 logs, got {logs}");
            assert!(leaves >= 10, "{name}: expected >=10 leaves, got {leaves}");
        }
    }

    /// A `pile_hay` placed at a flat ground makes a hay mound: only on air above a sturdy top
    /// face, one or two blocks thick, deterministic for a given random.
    #[test]
    fn pile_hay_is_a_block_pile_of_hay_on_sturdy_ground() {
        let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vanilla/26.3/generated");
        let root = data.join("data/minecraft");
        if !root.exists() {
            return;
        }
        let Some(feature) = StandaloneFeature::load(&root, "minecraft:pile_hay") else {
            panic!("pile_hay must parse");
        };
        assert!(matches!(&*feature.kind, Kind::BlockPile(_)));
        assert!(feature.modifiers.is_empty());

        let air = ferrite_data::blocks::default_state("minecraft:air").unwrap();
        let grass = ferrite_data::blocks::default_state("minecraft:grass_block").unwrap();
        struct FlatHost(u16, u16);
        impl Host for FlatHost {
            fn ocean_floor(&self, _: (i32, i32), _: i32, _: i32) -> i32 {
                10
            }
            fn block(&self, _: i32, y: i32, _: i32) -> Option<u16> {
                Some(if y < 10 { self.0 } else { self.1 })
            }
            fn biome(&self, _: i32, _: i32, _: i32) -> String {
                "minecraft:plains".to_owned()
            }
        }
        let host = FlatHost(grass, air);
        let features = Features {
            step: 4,
            entries: Vec::new(),
            climates: Arc::new(HashMap::new()),
        };
        let run = |seed: u64| {
            let mut blocks = vec![air; 32 * 256];
            for col in 0..256usize {
                blocks[9 * 256 + col] = grass;
            }
            let mut overlay = FxMap::default();
            let mut random = WorldgenRandom::new(seed);
            features.place_standalone(
                &feature,
                777,
                (0, 0),
                (0, 0),
                0,
                32,
                &mut blocks,
                &host,
                None,
                &mut overlay,
                &mut random,
                [8, 10, 8],
            );
            blocks
        };
        let hay_name = |b: u16| {
            ferrite_data::blocks::state(b).is_some_and(|(n, _)| n == "minecraft:hay_block")
        };
        let blocks = run(5);
        let hay: Vec<usize> = (0..blocks.len()).filter(|&i| hay_name(blocks[i])).collect();
        assert!(hay.len() >= 4, "a pile has hay, got {}", hay.len());
        for &i in &hay {
            let (y, col) = (i / 256, i % 256);
            let (x, z) = (col % 16, col / 16);
            assert!((10..=11).contains(&y), "hay at y {y}");
            assert!(x.abs_diff(8) <= 3 && z.abs_diff(8) <= 3, "hay at {x},{z}");
            // Never floating: the block below is the ground or hay.
            let below = blocks[i - 256];
            assert!(below == grass || hay_name(below), "hay without support");
        }
        assert_eq!(run(5), blocks, "the same random gives the same pile");
        assert_ne!(run(6), blocks, "another random gives another pile");

        // `origin.getY() < minY + 5` places nothing.
        let mut blocks = vec![air; 32 * 256];
        let mut overlay = FxMap::default();
        features.place_standalone(
            &feature,
            777,
            (0, 0),
            (0, 0),
            0,
            32,
            &mut blocks,
            &host,
            None,
            &mut overlay,
            &mut WorldgenRandom::new(5),
            [8, 4, 8],
        );
        assert!(blocks.iter().all(|&b| b == air));
    }

    /// `RotatedBlockProvider` draws `Direction.getRandom` (six values) and sets the axis from it.
    #[test]
    fn rotated_provider_sets_the_axis_from_a_random_direction() {
        let json = serde_json::json!({
            "type": "minecraft:rotated",
            "state": {"id": "minecraft:hay_block", "properties": {"axis": "y"}}
        });
        let provider = state_provider(None, &json).expect("rotated parses");
        let air = ferrite_data::blocks::default_state("minecraft:air").unwrap();
        struct Nothing;
        impl Host for Nothing {
            fn ocean_floor(&self, _: (i32, i32), _: i32, _: i32) -> i32 {
                0
            }
            fn block(&self, _: i32, _: i32, _: i32) -> Option<u16> {
                None
            }
            fn biome(&self, _: i32, _: i32, _: i32) -> String {
                String::new()
            }
        }
        let mut blocks = vec![air; 16 * 256];
        let mut scratch = Scratch::default();
        let world = World {
            seed: 1,
            chunk: (0, 0),
            origin: (0, 0),
            min_y: 0,
            depth: 16,
            blocks: &mut blocks,
            host: &Nothing,
            frozen: None,
            scratch: &mut scratch,
            climates: &HashMap::new(),
            overlay: &mut FxMap::default(),
        };
        let mut random = WorldgenRandom::new(3);
        let mut mirror = WorldgenRandom::new(3);
        let mut axes = HashSet::new();
        for _ in 0..60 {
            let state = world.sample_provider(&provider, &mut random, [0, 0, 0]);
            let direction = mirror.next_i32_bound(6);
            let want = match direction {
                0 | 1 => "y",
                2 | 3 => "z",
                _ => "x",
            };
            let (name, props) = ferrite_data::blocks::state(state).unwrap();
            assert_eq!(name, "minecraft:hay_block");
            assert!(props.contains(&("axis", want)), "{props:?} want {want}");
            axes.insert(want);
        }
        assert_eq!(axes.len(), 3);
    }

    /// The bone-meal list is the biome's placed features in JSON order, mapped to the configured
    /// features in `can_spawn_from_bone_meal`; nether biomes have none.
    #[test]
    fn bone_meal_features_keep_vanilla_biome_order_and_tag() {
        let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vanilla/26.3/generated");
        let root = data.join("data/minecraft");
        if !root.exists() {
            return;
        }
        assert_eq!(
            bone_meal_features(&root, "minecraft:plains"),
            ["minecraft:flower_plain"]
        );
        // Meadow lists `flower_meadow` before `wildflower`; the list keeps that order.
        assert_eq!(
            bone_meal_features(&root, "minecraft:meadow"),
            ["minecraft:flower_meadow", "minecraft:wildflower"]
        );
        assert_eq!(
            bone_meal_features(&root, "minecraft:forest"),
            ["minecraft:flower_default"]
        );
        assert!(bone_meal_features(&root, "minecraft:soul_sand_valley").is_empty());
    }

    /// Bone meal places the configured feature directly: a plains flower survives on grass and
    /// not on a block outside `supports_vegetation`.
    #[test]
    fn bone_meal_flower_placement_uses_the_simple_block_provider() {
        let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vanilla/26.3/generated");
        let root = data.join("data/minecraft");
        if !root.exists() {
            return;
        }
        struct Ground {
            air: u16,
            soil: u16,
            other: u16,
        }
        impl Host for Ground {
            fn ocean_floor(&self, _: (i32, i32), _: i32, _: i32) -> i32 {
                0
            }
            fn block(&self, _: i32, y: i32, _: i32) -> Option<u16> {
                Some(match y {
                    64 => self.soil,
                    65 => self.air,
                    _ => self.other,
                })
            }
            fn biome(&self, _: i32, _: i32, _: i32) -> String {
                "minecraft:plains".to_owned()
            }
        }
        let state = |name: &str| ferrite_data::blocks::default_state(name).unwrap();
        let air = state("minecraft:air");
        let grass = state("minecraft:grass_block");
        let stone = state("minecraft:stone");
        let host = Ground {
            air,
            soil: grass,
            other: stone,
        };
        let placed = place_bone_meal_feature(
            &root,
            "minecraft:flower_plain",
            &host,
            [3, 65, 3],
            -64,
            384,
            7,
        );
        assert_eq!(placed.len(), 1, "{placed:?}");
        let (at, flower) = placed[0];
        assert_eq!(at, [3, 65, 3]);
        let (name, _) = ferrite_data::blocks::state(flower).unwrap();
        assert!(
            matches!(
                name,
                "minecraft:dandelion"
                    | "minecraft:poppy"
                    | "minecraft:azure_bluet"
                    | "minecraft:oxeye_daisy"
                    | "minecraft:cornflower"
                    | "minecraft:orange_tulip"
                    | "minecraft:red_tulip"
                    | "minecraft:pink_tulip"
                    | "minecraft:white_tulip"
            ),
            "{name}"
        );
        let host = Ground {
            air,
            soil: stone,
            other: stone,
        };
        assert!(
            place_bone_meal_feature(
                &root,
                "minecraft:flower_plain",
                &host,
                [3, 65, 3],
                -64,
                384,
                7,
            )
            .is_empty()
        );
    }

    #[test]
    fn sculk_patch_honors_can_spread_from_growth_rounds_veins_and_shrieker() {
        let air = ferrite_data::blocks::default_state("minecraft:air").unwrap();
        let deepslate = ferrite_data::blocks::default_state("minecraft:deepslate").unwrap();
        let sculk = ferrite_data::blocks::default_state("minecraft:sculk").unwrap();
        let shrieker = ferrite_data::blocks::state_id(
            "minecraft:sculk_shrieker",
            &[
                ("can_summon", "true"),
                ("shrieking", "false"),
                ("waterlogged", "false"),
            ],
        )
        .unwrap();
        let min_y = 0;
        let height = 16;
        let mut blocks = vec![air; 16 * 16 * height as usize];
        // Solid deepslate floor at y=0..=5, open air at y=6..15.
        for y in 0..=5 {
            for z in 0..16 {
                for x in 0..16 {
                    let idx = (y as usize) * 256 + (z as usize) * 16 + (x as usize);
                    blocks[idx] = deepslate;
                }
            }
        }
        struct EmptyHost;
        impl Host for EmptyHost {
            fn ocean_floor(&self, _: (i32, i32), _: i32, _: i32) -> i32 {
                0
            }
            fn block(&self, _: i32, _: i32, _: i32) -> Option<u16> {
                None
            }
            fn biome(&self, _: i32, _: i32, _: i32) -> String {
                "minecraft:deep_dark".to_owned()
            }
        }
        let mut rng = WorldgenRandom::new(42);
        let mut scratch = Scratch::default();
        let climates = HashMap::new();
        let mut overlay = FxMap::default();
        {
            let mut world = World {
                seed: 42,
                chunk: (0, 0),
                origin: (0, 0),
                min_y,
                depth: height,
                blocks: &mut blocks,
                host: &EmptyHost,
                frozen: None,
                scratch: &mut scratch,
                climates: &climates,
                overlay: &mut overlay,
            };
            // Floating air at y=10 cannot spread (no solid neighbor).
            world.place_sculk_patch(10, 32, 64, 1, 1, 0.5, (1, 2), &mut rng, [8, 10, 8]);
        }
        assert!(
            !blocks.contains(&sculk),
            "sculk_patch must not spread when canSpreadFrom is false"
        );

        // Origin at y=6 touches deepslate floor at y=5.
        {
            let mut world = World {
                seed: 42,
                chunk: (0, 0),
                origin: (0, 0),
                min_y,
                depth: height,
                blocks: &mut blocks,
                host: &EmptyHost,
                frozen: None,
                scratch: &mut scratch,
                climates: &climates,
                overlay: &mut overlay,
            };
            world.place_sculk_patch(10, 32, 64, 1, 1, 0.5, (2, 2), &mut rng, [8, 6, 8]);
        }
        assert!(blocks.contains(&sculk), "sculk_patch must place sculk");
        assert!(
            blocks.contains(&shrieker),
            "sculk_patch with growth_rounds/extra_rare_growths must place sculk_shrieker[can_summon=true]"
        );
    }
}
