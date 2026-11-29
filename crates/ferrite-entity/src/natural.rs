//! Vanilla `NaturalSpawner`: the per-chunk, per-category natural spawn cycle.
//!
//! Every spawnable chunk gets one attempt per category and tick (the persistent `creature`
//! category only every 400 game ticks). An attempt starts at a random block of the chunk and
//! walks up to three clusters of `nextInt(6) - nextInt(6)` scatter steps, validating each
//! position the way `isValidSpawnPostitionForType` and `isValidPositionForMob` do: distance to
//! the nearest player and the world spawn, the biome (or structure) spawn list, the spawn cost
//! budget, the placement type, the per-kind `checkSpawnRules` predicate and free space.
//!
//! The category caps are the vanilla ones, applied globally (per 17x17 spawnable chunks) and
//! locally (per player within 128 blocks).

use crate::mob::{self, MobKind};
use crate::physics;
use crate::rng::Rng;
use crate::spawn::{SpawnEntry, SpawnEnv};
use crate::store::{EntityRecord, EntityStore, Flags};
use ferrite_math::{AABB, Vec3};

/// Vanilla `MobCategory` (the spawning ones; `misc` never spawns naturally).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Category {
    Monster,
    Creature,
    Ambient,
    Axolotls,
    UndergroundWaterCreature,
    WaterCreature,
    WaterAmbient,
}

impl Category {
    pub const ALL: [Self; 7] = [
        Self::Monster,
        Self::Creature,
        Self::Ambient,
        Self::Axolotls,
        Self::UndergroundWaterCreature,
        Self::WaterCreature,
        Self::WaterAmbient,
    ];

    /// The category of a vanilla `spawns_by_category` key or entity data name.
    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "monster" => Self::Monster,
            "creature" => Self::Creature,
            "ambient" => Self::Ambient,
            "axolotls" => Self::Axolotls,
            "underground_water_creature" => Self::UndergroundWaterCreature,
            "water_creature" => Self::WaterCreature,
            "water_ambient" => Self::WaterAmbient,
            _ => return None,
        })
    }

    fn index(self) -> usize {
        self as usize
    }

    /// `MobCategory.getMaxInstancesPerChunk`.
    pub fn cap(self) -> usize {
        match self {
            Self::Monster => 70,
            Self::Creature => 10,
            Self::Ambient => 15,
            Self::Axolotls | Self::UndergroundWaterCreature | Self::WaterCreature => 5,
            Self::WaterAmbient => 20,
        }
    }

    /// `MobCategory.isFriendly`: everything but the monsters.
    pub fn is_friendly(self) -> bool {
        self != Self::Monster
    }

    /// `MobCategory.isPersistent`: only the creatures, which spawn every 400 ticks.
    pub fn is_persistent(self) -> bool {
        self == Self::Creature
    }

    /// `MobCategory.getDespawnDistance`.
    pub fn despawn_distance(self) -> f64 {
        if self == Self::WaterAmbient {
            64.0
        } else {
            128.0
        }
    }
}

/// A biome's `spawn_costs` entry for one entity type: each spawned mob adds `charge` to a
/// potential field and a new spawn is refused when the field at its position exceeds the budget.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpawnCost {
    pub charge: f64,
    pub energy_budget: f64,
}

/// `SpawnState.canSpawnForCategory` divides the cap by this many chunks.
const SPAWN_CHUNK_AREA: usize = 17 * 17;
/// Squared minimum distance to the nearest player (24 blocks).
const MIN_DISTANCE_SQ: f64 = 576.0;
/// `ChunkMap.playerIsCloseEnoughForSpawning`: 128 blocks, squared.
const CLOSE_ENOUGH_SQ: f64 = 16_384.0;
/// Persistent categories only spawn every this many game ticks.
const PERSISTENT_INTERVAL: i64 = 400;

/// Everything one pass needs besides the world and the entities.
pub struct PassParams<'a> {
    pub players: &'a [Vec3],
    /// The chunks that may take natural spawns (`ServerLevel.tickChunks` candidates).
    pub chunks: &'a [(i32, i32)],
    /// How many chunks count towards the global cap (vanilla `getNaturalSpawnChunkCount`).
    pub spawnable_chunks: usize,
    pub game_time: i64,
    /// `spawn_mobs`: animals and other friendly categories.
    pub friendlies: bool,
    /// Monsters: not Peaceful, `spawn_monsters` and `spawn_mobs` on.
    pub enemies: bool,
    pub peaceful: bool,
    pub hard: bool,
    /// The world respawn point, when it is in this dimension (no spawns within 24 blocks).
    pub spawn_point: Option<[f64; 3]>,
    pub min_y: i32,
    /// Counted mobs per category held by the other regions of the same dimension; vanilla
    /// counts the whole level, so the global cap sums every region.
    pub other_counts: [usize; 7],
}

/// Names and leashes mark a mob persistent, which keeps it out of the cap counts.
fn counts_towards_cap(store: &EntityStore, key: crate::id::EntityKey) -> bool {
    store.data(key).is_some_and(|data| {
        data.custom_name.is_none()
            && data
                .mob
                .as_ref()
                .is_some_and(|mob| mob.leash.is_none() && !mob.persistent)
    })
}

/// The mobs of each category that count towards the global spawn cap in `store`
/// (`SpawnState.mobCategoryCounts`), for regions to share with their dimension.
pub fn census(store: &EntityStore) -> [usize; 7] {
    SpawnState::new(store, &[], [0; 7]).global
}

/// The entity category of a mob kind, from the vanilla entity data.
pub fn category_of(kind: MobKind) -> Option<Category> {
    Category::from_name(kind.props().category)
}

/// Vanilla `SpawnState`: live mob counts per category, globally and per nearby player, plus
/// the potential field of the spawn-cost mobs.
struct SpawnState {
    global: [usize; 7],
    /// `local[player][category]`: mobs near that player (within 128 blocks of its chunk).
    local: Vec<[usize; 7]>,
    charges: Option<Vec<([i32; 3], f64)>>,
}

fn player_close(player: &Vec3, cx: i32, cz: i32) -> bool {
    let dx = player.x - f64::from(cx * 16 + 8);
    let dz = player.z - f64::from(cz * 16 + 8);
    dx * dx + dz * dz < CLOSE_ENOUGH_SQ
}

impl SpawnState {
    fn new(store: &EntityStore, players: &[Vec3], other: [usize; 7]) -> Self {
        let mut state = Self {
            global: other,
            local: vec![[0; 7]; players.len()],
            charges: None,
        };
        for key in store.keys() {
            let key = *key;
            let Some(kind) = store
                .data(key)
                .and_then(|data| data.mob.as_ref().map(|mob| mob.kind))
            else {
                continue;
            };
            if store
                .flags(key)
                .is_some_and(|flags| flags.has(Flags::REMOVED))
            {
                continue;
            }
            let Some(category) = category_of(kind) else {
                continue;
            };
            if !counts_towards_cap(store, key) {
                continue;
            }
            let Some(pos) = store.pos(key) else { continue };
            state.add_mob(
                players,
                category,
                pos.x.floor() as i32 >> 4,
                pos.z.floor() as i32 >> 4,
            );
        }
        state
    }

    fn add_mob(&mut self, players: &[Vec3], category: Category, cx: i32, cz: i32) {
        self.global[category.index()] += 1;
        for (player, counts) in players.iter().zip(self.local.iter_mut()) {
            if player_close(player, cx, cz) {
                counts[category.index()] += 1;
            }
        }
    }

    /// `canSpawnForCategoryGlobal`.
    fn global_ok(&self, category: Category, spawnable_chunks: usize) -> bool {
        self.global[category.index()]
            < category.cap().saturating_mul(spawnable_chunks) / SPAWN_CHUNK_AREA
    }

    /// `canSpawnForCategoryLocal`: every player near the chunk is under the per-player cap.
    fn local_ok(&self, players: &[Vec3], category: Category, cx: i32, cz: i32) -> bool {
        players
            .iter()
            .zip(&self.local)
            .filter(|(player, _)| player_close(player, cx, cz))
            .all(|(_, counts)| counts[category.index()] < category.cap())
    }

    /// `PotentialCalculator.getPotentialEnergyChange` of one more charge at `at`.
    fn energy_change(&self, at: [i32; 3], charge: f64) -> f64 {
        self.charges.as_ref().map_or(0.0, |charges| {
            charges
                .iter()
                .map(|(pos, other)| {
                    let dx = f64::from(pos[0] - at[0]);
                    let dy = f64::from(pos[1] - at[1]);
                    let dz = f64::from(pos[2] - at[2]);
                    let distance = (dx * dx + dy * dy + dz * dz).sqrt();
                    if distance == 0.0 {
                        f64::INFINITY
                    } else {
                        other * charge / distance
                    }
                })
                .sum()
        })
    }

    /// The charges of the cost-carrying mobs already in the world, built on first use.
    fn ensure_charges(&mut self, store: &EntityStore, env: &impl SpawnEnv) {
        if self.charges.is_some() {
            return;
        }
        let mut charges = Vec::new();
        for key in store.keys() {
            let key = *key;
            let Some(kind) = store
                .data(key)
                .and_then(|data| data.mob.as_ref().map(|mob| mob.kind))
            else {
                continue;
            };
            if !has_possible_cost(kind) {
                continue;
            }
            let Some(pos) = store.pos(key) else { continue };
            let at = [
                pos.x.floor() as i32,
                pos.y.floor() as i32,
                pos.z.floor() as i32,
            ];
            if let Some(cost) = env.spawn_cost(kind, at[0], at[1], at[2]) {
                charges.push((at, cost.charge));
            }
        }
        self.charges = Some(charges);
    }
}

/// The kinds any 26.3 biome gives a `spawn_costs` entry (soul sand valley, warped forest).
fn has_possible_cost(kind: MobKind) -> bool {
    matches!(
        kind,
        MobKind::Enderman | MobKind::Ghast | MobKind::Skeleton | MobKind::Strider
    )
}

/// `Mob.getMaxSpawnClusterSize` of the kinds that override the default of four.
pub(crate) fn max_cluster_size(kind: MobKind) -> i32 {
    match kind {
        MobKind::Horse
        | MobKind::Donkey
        | MobKind::Mule
        | MobKind::Llama
        | MobKind::TraderLlama => 6,
        MobKind::Cod | MobKind::Pufferfish | MobKind::TropicalFish | MobKind::Wolf => 8,
        MobKind::Salmon => 5,
        MobKind::Ghast | MobKind::HappyGhast | MobKind::Pillager => 1,
        _ => 4,
    }
}

/// `AgeableMob.finalizeSpawn`: every animal after the first of its group has a 5% chance to
/// spawn as a baby (`AgeableMobGroupData`, `babySpawnChance` 0.05).
fn maybe_baby(record: &mut EntityRecord, group_size: i32, rng: &mut Rng) {
    let Some(kind) = record.data.mob.as_ref().map(|m| m.kind) else {
        return;
    };
    // `AgeableMob` animals and the `AgeableWaterCreature`s (squid, glow squid, dolphin).
    let ageable = !removes_when_far_away(kind)
        || matches!(kind, MobKind::Squid | MobKind::GlowSquid | MobKind::Dolphin);
    if !ageable || group_size <= 0 || rng.next_f32() > 0.05 {
        return;
    }
    if let Some(mob) = record.data.mob.as_mut() {
        mob.age = crate::breed::BABY_AGE;
    }
    mob::sync_state_metadata(&mut record.data);
}

/// `SchoolSpawnGroupData`: the first fish of a cod, salmon or tropical-fish group leads, and
/// every later one follows it.
fn join_school(record: &mut EntityRecord, leader: &mut Option<uuid::Uuid>) {
    let uuid = record.data.uuid;
    let Some(mob) = record.data.mob.as_mut() else {
        return;
    };
    if !matches!(
        mob.kind,
        MobKind::Cod | MobKind::Salmon | MobKind::TropicalFish
    ) {
        return;
    }
    match leader {
        Some(lead) => mob.school_leader = Some(*lead),
        None => *leader = Some(uuid),
    }
}

/// `Mob.removeWhenFarAway` for natural spawns: every mob but the `Animal` subclasses.
pub fn removes_when_far_away(kind: MobKind) -> bool {
    !matches!(
        kind,
        MobKind::Chicken
            | MobKind::Cow
            | MobKind::Pig
            | MobKind::Sheep
            | MobKind::Horse
            | MobKind::Donkey
            | MobKind::Mule
            | MobKind::Llama
            | MobKind::TraderLlama
            | MobKind::Fox
            | MobKind::Wolf
            | MobKind::Cat
            | MobKind::Ocelot
            | MobKind::Panda
            | MobKind::Rabbit
            | MobKind::Turtle
            | MobKind::Parrot
            | MobKind::PolarBear
            | MobKind::Mooshroom
            | MobKind::Goat
            | MobKind::Camel
            | MobKind::Armadillo
            | MobKind::Frog
            | MobKind::Axolotl
            | MobKind::Strider
            | MobKind::Hoglin
            | MobKind::Sniffer
            | MobKind::Bee
            | MobKind::HappyGhast
            | MobKind::Nautilus
    )
}

// ---------------------------------------------------------------------------------------
// Block helpers.
// ---------------------------------------------------------------------------------------

fn props(state: u16) -> Option<&'static ferrite_data::block_props::BlockProps> {
    (usize::from(state) < ferrite_data::blocks::STATE_COUNT)
        .then(|| ferrite_data::block_props::get(state))
}

fn name_of(state: u16) -> Option<&'static str> {
    ferrite_data::blocks::state(state).map(|(name, _)| name)
}

fn in_block_tag(state: u16, tag: &str) -> bool {
    name_of(state).is_some_and(|name| ferrite_data::tags::contains("block", tag, name))
}

fn is_block(state: u16, name: &str) -> bool {
    name_of(state) == Some(name)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Fluid {
    None,
    Water,
    Lava,
}

fn fluid_of(state: u16) -> Fluid {
    use ferrite_data::block_props::FluidKind;
    match props(state).and_then(|p| p.fluid) {
        Some((FluidKind::Water | FluidKind::FlowingWater, ..)) => Fluid::Water,
        Some((FluidKind::Lava | FluidKind::FlowingLava, ..)) => Fluid::Lava,
        _ => Fluid::None,
    }
}

fn get(env: &impl SpawnEnv, x: i32, y: i32, z: i32) -> Option<u16> {
    env.block_state(x, y, z)
}

/// Whether the top face of the block below is sturdy: a collision box fills the footprint.
fn top_face_sturdy(state: u16) -> bool {
    props(state).is_some_and(|p| p.full_collision)
        || ferrite_data::block_props::collision_shape(state)
            .iter()
            .any(|b| b[0] <= 0.0 && b[2] <= 0.0 && b[3] >= 1.0 && b[5] >= 1.0)
}

/// `BlockState.isValidSpawn`: a sturdy top face and no strong light, with leaves only for
/// ocelots and parrots.
fn valid_spawn_block(state: u16, kind: MobKind) -> bool {
    if name_of(state).is_some_and(|name| name.ends_with("_leaves")) {
        return matches!(kind, MobKind::Ocelot | MobKind::Parrot);
    }
    top_face_sturdy(state) && props(state).is_some_and(|p| p.light_emission < 14)
}

/// `NaturalSpawner.isValidEmptySpawnBlock`.
fn valid_empty_block(state: u16, fire_immune: bool) -> bool {
    let Some(p) = props(state) else { return false };
    if p.full_collision || p.is_signal_source || p.fluid.is_some() {
        return false;
    }
    if in_block_tag(state, "prevent_mob_spawning_inside") {
        return false;
    }
    fire_immune || !is_dangerous(state)
}

/// `Type.isBlockDangerous`: fire and the damaging plants.
fn is_dangerous(state: u16) -> bool {
    name_of(state).is_some_and(|name| {
        matches!(
            name,
            "minecraft:fire"
                | "minecraft:soul_fire"
                | "minecraft:magma_block"
                | "minecraft:wither_rose"
                | "minecraft:sweet_berry_bush"
                | "minecraft:cactus"
                | "minecraft:powder_snow"
        )
    })
}

// ---------------------------------------------------------------------------------------
// Placement types and per-kind predicates.
// ---------------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
enum Placement {
    OnGround,
    InWater,
    InLava,
    NoRestrictions,
}

fn placement_of(kind: MobKind) -> Placement {
    match kind {
        MobKind::Axolotl
        | MobKind::Cod
        | MobKind::Dolphin
        | MobKind::Drowned
        | MobKind::Guardian
        | MobKind::ElderGuardian
        | MobKind::Pufferfish
        | MobKind::Salmon
        | MobKind::Squid
        | MobKind::GlowSquid
        | MobKind::TropicalFish
        | MobKind::Nautilus => Placement::InWater,
        MobKind::Strider => Placement::InLava,
        MobKind::Evoker
        | MobKind::Fox
        | MobKind::Illusioner
        | MobKind::Panda
        | MobKind::Phantom
        | MobKind::Shulker
        | MobKind::TraderLlama
        | MobKind::Vex
        | MobKind::Vindicator
        | MobKind::Warden => Placement::NoRestrictions,
        _ => Placement::OnGround,
    }
}

/// `SpawnPlacementType.isSpawnPositionOk`.
fn placement_ok(env: &impl SpawnEnv, kind: MobKind, x: i32, y: i32, z: i32) -> bool {
    let fire_immune = kind.props().fire_immune;
    match placement_of(kind) {
        Placement::NoRestrictions => true,
        Placement::OnGround => {
            let (Some(below), Some(at), Some(above)) = (
                get(env, x, y - 1, z),
                get(env, x, y, z),
                get(env, x, y + 1, z),
            ) else {
                return false;
            };
            valid_spawn_block(below, kind)
                && valid_empty_block(at, fire_immune)
                && valid_empty_block(above, fire_immune)
        }
        Placement::InWater => {
            let (Some(at), Some(above)) = (get(env, x, y, z), get(env, x, y + 1, z)) else {
                return false;
            };
            fluid_of(at) == Fluid::Water && !props(above).is_some_and(|p| p.is_redstone_conductor)
        }
        Placement::InLava => get(env, x, y, z).is_some_and(|at| fluid_of(at) == Fluid::Lava),
    }
}

/// `Animal.isBrightEnoughToSpawn`: light above eight.
fn bright_enough(env: &impl SpawnEnv, x: i32, y: i32, z: i32) -> bool {
    env.light(x, y, z) > 8
}

/// `Monster.isDarkEnoughToSpawn`.
fn dark_enough(env: &impl SpawnEnv, x: i32, y: i32, z: i32, rng: &mut Rng) -> bool {
    if i32::from(env.sky_light(x, y, z)) > rng.next_int(32) {
        return false;
    }
    let (min, max, block_limit) = env.monster_light_test();
    if block_limit < 15 && i32::from(env.block_light(x, y, z)) > block_limit {
        return false;
    }
    let light = if env.thundering() {
        env.light_thundering(x, y, z)
    } else {
        env.light(x, y, z)
    };
    let limit = if max > min {
        min + rng.next_int(max - min + 1)
    } else {
        min
    };
    i32::from(light) <= limit
}

/// `Mob.checkMobSpawnRules`: the block below accepts a spawn.
fn mob_rules(env: &impl SpawnEnv, kind: MobKind, x: i32, y: i32, z: i32) -> bool {
    get(env, x, y - 1, z).is_some_and(|below| valid_spawn_block(below, kind))
}

fn monster_rules(
    env: &impl SpawnEnv,
    kind: MobKind,
    x: i32,
    y: i32,
    z: i32,
    rng: &mut Rng,
) -> bool {
    dark_enough(env, x, y, z, rng) && mob_rules(env, kind, x, y, z)
}

fn below_in_tag(env: &impl SpawnEnv, x: i32, y: i32, z: i32, tag: &str) -> bool {
    get(env, x, y - 1, z).is_some_and(|below| in_block_tag(below, tag))
}

fn tagged_animal(env: &impl SpawnEnv, x: i32, y: i32, z: i32, tag: &str) -> bool {
    below_in_tag(env, x, y, z, tag) && bright_enough(env, x, y, z)
}

fn is_water_at(env: &impl SpawnEnv, x: i32, y: i32, z: i32) -> bool {
    get(env, x, y, z).is_some_and(|s| fluid_of(s) == Fluid::Water)
}

fn is_water_block(env: &impl SpawnEnv, x: i32, y: i32, z: i32) -> bool {
    get(env, x, y, z).is_some_and(|s| is_block(s, "minecraft:water"))
}

/// `WaterAnimal.checkSurfaceWaterAnimalSpawnRules`: the 13 blocks under the sea level.
fn surface_water_rules(env: &impl SpawnEnv, x: i32, y: i32, z: i32) -> bool {
    let sea = env.sea_level();
    y >= sea - 13 && y <= sea && is_water_at(env, x, y - 1, z) && is_water_block(env, x, y + 1, z)
}

/// `Level.canSeeSkyFromBelowWater`: only water between the block and the sky.
fn sky_through_water(env: &impl SpawnEnv, x: i32, y: i32, z: i32) -> bool {
    let top = env.height(x, z).unwrap_or(y + 1).max(y + 1);
    for scan in (y + 1)..=top.min(y + 320) {
        match get(env, x, scan, z) {
            Some(state) => {
                let p = props(state);
                let clear = p.is_some_and(|p| p.is_air) || fluid_of(state) == Fluid::Water;
                if !clear && p.is_some_and(|p| p.light_opacity > 0 || p.blocks_motion) {
                    return false;
                }
            }
            None => return true,
        }
    }
    true
}

fn biome_has_tag(env: &impl SpawnEnv, x: i32, y: i32, z: i32, tag: &str) -> bool {
    env.biome(x, y, z)
        .is_some_and(|b| ferrite_data::tags::contains("worldgen/biome", tag, &b))
}

/// `checkSpawnRules` of the registered placement for each kind, evaluated on a natural spawn.
fn spawn_rules(
    env: &impl SpawnEnv,
    kind: MobKind,
    params: &PassParams<'_>,
    at: [i32; 3],
    rng: &mut Rng,
) -> bool {
    let [x, y, z] = at;
    let not_peaceful = !params.peaceful;
    match kind {
        MobKind::Bogged
        | MobKind::CaveSpider
        | MobKind::Creeper
        | MobKind::Enderman
        | MobKind::Giant
        | MobKind::Skeleton
        | MobKind::Spider
        | MobKind::WitherSkeleton
        | MobKind::Witch
        | MobKind::Wither
        | MobKind::Creaking
        | MobKind::Zombie
        | MobKind::ZombieHorse
        | MobKind::ZombieVillager
        | MobKind::Evoker
        | MobKind::Illusioner
        | MobKind::Ravager
        | MobKind::Vex
        | MobKind::Vindicator
        | MobKind::Warden
        | MobKind::Endermite
        | MobKind::Silverfish => monster_rules(env, kind, x, y, z, rng),
        MobKind::Husk | MobKind::Parched => {
            monster_rules(env, kind, x, y, z, rng) && env.can_see_sky(x, y - 1, z)
        }
        MobKind::Stray => {
            let mut top = y;
            while get(env, x, top + 1, z).is_some_and(|s| is_block(s, "minecraft:powder_snow")) {
                top += 1;
            }
            monster_rules(env, kind, x, y, z, rng) && env.can_see_sky(x, top, z)
        }
        MobKind::Blaze | MobKind::Breeze | MobKind::Zoglin => mob_rules(env, kind, x, y, z),
        MobKind::Pillager => env.block_light(x, y, z) <= 8 && mob_rules(env, kind, x, y, z),
        MobKind::Ghast => not_peaceful && rng.next_int(20) == 0 && mob_rules(env, kind, x, y, z),
        MobKind::MagmaCube => not_peaceful,
        MobKind::SulfurCube => true,
        MobKind::Piglin | MobKind::Hoglin => {
            get(env, x, y - 1, z).is_some_and(|b| !is_block(b, "minecraft:nether_wart_block"))
        }
        MobKind::ZombifiedPiglin => {
            not_peaceful
                && get(env, x, y - 1, z)
                    .is_some_and(|b| !is_block(b, "minecraft:nether_wart_block"))
        }
        MobKind::Slime => slime_rules(env, params, at, rng),
        MobKind::Drowned => {
            if !is_water_at(env, x, y - 1, z) {
                return false;
            }
            let ok = not_peaceful && dark_enough(env, x, y, z, rng) && is_water_at(env, x, y, z);
            if !ok || !mob_rules(env, kind, x, y, z) {
                return false;
            }
            if biome_has_tag(env, x, y, z, "more_frequent_drowned_spawns") {
                rng.next_int(15) == 0
            } else {
                rng.next_int(40) == 0 && y < env.sea_level() - 5
            }
        }
        MobKind::Guardian | MobKind::ElderGuardian => {
            (rng.next_int(20) == 0 || !sky_through_water(env, x, y, z))
                && not_peaceful
                && is_water_at(env, x, y, z)
                && is_water_at(env, x, y - 1, z)
        }
        MobKind::Cod
        | MobKind::Pufferfish
        | MobKind::Salmon
        | MobKind::Squid
        | MobKind::Dolphin => surface_water_rules(env, x, y, z),
        MobKind::TropicalFish => {
            is_water_at(env, x, y - 1, z)
                && is_water_block(env, x, y + 1, z)
                && (biome_has_tag(env, x, y, z, "allows_tropical_fish_spawns_at_any_height")
                    || surface_water_rules(env, x, y, z))
        }
        MobKind::GlowSquid => {
            y <= env.sea_level() - 33
                && env.block_light(x, y, z) == 0
                && is_water_block(env, x, y, z)
        }
        MobKind::Axolotl => below_in_tag(env, x, y, z, "axolotls_spawnable_on"),
        MobKind::Nautilus => {
            let sea = env.sea_level();
            y >= sea - 25
                && y <= sea + 5
                && is_water_at(env, x, y - 1, z)
                && is_water_block(env, x, y + 1, z)
        }
        MobKind::Armadillo => tagged_animal(env, x, y, z, "armadillo_spawnable_on"),
        MobKind::Camel => tagged_animal(env, x, y, z, "camels_spawnable_on"),
        MobKind::Goat => tagged_animal(env, x, y, z, "goats_spawnable_on"),
        MobKind::Wolf => tagged_animal(env, x, y, z, "wolves_spawnable_on"),
        MobKind::Fox => tagged_animal(env, x, y, z, "foxes_spawnable_on"),
        MobKind::Parrot => tagged_animal(env, x, y, z, "parrots_spawnable_on"),
        MobKind::Rabbit => tagged_animal(env, x, y, z, "rabbits_spawnable_on"),
        MobKind::Mooshroom => tagged_animal(env, x, y, z, "mooshrooms_spawnable_on"),
        MobKind::Frog => tagged_animal(env, x, y, z, "frogs_spawnable_on"),
        MobKind::Ocelot => rng.next_int(3) != 0,
        MobKind::PolarBear => {
            if biome_has_tag(env, x, y, z, "polar_bears_spawn_on_alternate_blocks") {
                bright_enough(env, x, y, z)
                    && below_in_tag(env, x, y, z, "polar_bears_spawnable_on_alternate")
            } else {
                tagged_animal(env, x, y, z, "animals_spawnable_on")
            }
        }
        MobKind::Turtle => {
            y < env.sea_level() + 4
                && get(env, x, y - 1, z).is_some_and(|b| in_block_tag(b, "sand"))
                && bright_enough(env, x, y, z)
        }
        MobKind::Strider => {
            let mut top = y;
            while get(env, x, top, z).is_some_and(|s| fluid_of(s) == Fluid::Lava) {
                top += 1;
            }
            get(env, x, top, z).is_some_and(|s| props(s).is_some_and(|p| p.is_air))
        }
        MobKind::Bat => {
            let surface = env.height(x, z).unwrap_or(i32::MAX);
            if y >= surface || rng.next_int(2) == 1 {
                return false;
            }
            if i32::from(env.light(x, y, z)) > rng.next_int(4) {
                return false;
            }
            below_in_tag(env, x, y, z, "bats_spawnable_on") && mob_rules(env, kind, x, y, z)
        }
        MobKind::Chicken
        | MobKind::Cow
        | MobKind::Pig
        | MobKind::Sheep
        | MobKind::Horse
        | MobKind::Donkey
        | MobKind::Mule
        | MobKind::Llama
        | MobKind::TraderLlama
        | MobKind::Panda
        | MobKind::Cat
        | MobKind::HappyGhast => tagged_animal(env, x, y, z, "animals_spawnable_on"),
        _ => mob_rules(env, kind, x, y, z),
    }
}

/// `Slime.checkSlimeSpawnRules`: swamp surface slimes by moon phase, otherwise slime chunks
/// below y 40.
fn slime_rules(env: &impl SpawnEnv, params: &PassParams<'_>, at: [i32; 3], rng: &mut Rng) -> bool {
    let [x, y, z] = at;
    if params.peaceful {
        return false;
    }
    if biome_has_tag(env, x, y, z, "allows_surface_slime_spawns")
        && y > 50
        && y < 70
        && rng.next_f32() < env.surface_slime_chance()
        && i32::from(env.light(x, y, z)) <= rng.next_int(8)
    {
        return mob_rules(env, MobKind::Slime, x, y, z);
    }
    let in_slime_chunk = is_slime_chunk(env.world_seed(), x.div_euclid(16), z.div_euclid(16));
    rng.next_int(10) == 0 && in_slime_chunk && y < 40 && mob_rules(env, MobKind::Slime, x, y, z)
}

/// `WorldgenRandom.seedSlimeChunk(x, z, seed, 987234911).nextInt(10) == 0`.
pub fn is_slime_chunk(world_seed: i64, cx: i32, cz: i32) -> bool {
    let seed = world_seed
        .wrapping_add(i64::from(cx.wrapping_mul(cx).wrapping_mul(4_987_142)))
        .wrapping_add(i64::from(cx.wrapping_mul(5_947_611)))
        .wrapping_add(i64::from(cz.wrapping_mul(cz)).wrapping_mul(4_392_871))
        .wrapping_add(i64::from(cz.wrapping_mul(389_711)))
        ^ 987_234_911;
    java_next_int(seed, 10) == 0
}

/// `java.util.Random(seed).nextInt(bound)`.
fn java_next_int(seed: i64, bound: i32) -> i32 {
    const MULT: i64 = 0x5_DEEC_E66D;
    const MASK: i64 = (1 << 48) - 1;
    let mut state = (seed ^ MULT) & MASK;
    let mut next = |bits: u32| -> i32 {
        state = (state.wrapping_mul(MULT).wrapping_add(0xB)) & MASK;
        (state >> (48 - bits)) as i32
    };
    if bound & (bound - 1) == 0 {
        return ((i64::from(bound) * i64::from(next(31))) >> 31) as i32;
    }
    loop {
        let bits = next(31);
        let value = bits % bound;
        if bits.wrapping_sub(value).wrapping_add(bound - 1) >= 0 {
            return value;
        }
    }
}

// ---------------------------------------------------------------------------------------
// The spawn cycle.
// ---------------------------------------------------------------------------------------

/// Fallback lists for worlds without biome data (superflat tests): the four farm animals and
/// the classic monsters.
fn fallback_table(category: Category) -> &'static [SpawnEntry] {
    const fn entry(kind: MobKind, min: i32, max: i32) -> SpawnEntry {
        SpawnEntry {
            kind,
            weight: 1,
            min,
            max,
        }
    }
    const CREATURES: [SpawnEntry; 4] = [
        entry(MobKind::Chicken, 4, 4),
        entry(MobKind::Cow, 4, 4),
        entry(MobKind::Pig, 4, 4),
        entry(MobKind::Sheep, 4, 4),
    ];
    const MONSTERS: [SpawnEntry; 5] = [
        entry(MobKind::Zombie, 4, 4),
        entry(MobKind::Skeleton, 4, 4),
        entry(MobKind::Spider, 4, 4),
        entry(MobKind::Creeper, 4, 4),
        entry(MobKind::Witch, 1, 1),
    ];
    match category {
        Category::Creature => &CREATURES,
        Category::Monster => &MONSTERS,
        _ => &[],
    }
}

/// `WeightedList.getRandom`.
fn pick(table: &[SpawnEntry], rng: &mut Rng) -> Option<SpawnEntry> {
    let total: i32 = table.iter().map(|entry| entry.weight.max(0)).sum();
    if total <= 0 {
        return None;
    }
    let mut roll = rng.next_int(total);
    table.iter().copied().find(|entry| {
        roll -= entry.weight.max(0);
        roll < 0
    })
}

/// Whether a mob's spawn box is free of block collisions (`Level.noCollision(spawnAABB)`).
fn box_free(env: &impl SpawnEnv, kind: MobKind, x: i32, y: i32, z: i32) -> bool {
    let width = f64::from(kind.props().width);
    let height = f64::from(kind.props().height);
    let cx = f64::from(x) + 0.5;
    let cz = f64::from(z) + 0.5;
    let area = AABB {
        min: Vec3::new(cx - width / 2.0, f64::from(y), cz - width / 2.0),
        max: Vec3::new(cx + width / 2.0, f64::from(y) + height, cz + width / 2.0),
    };
    physics::no_collision(env, area)
}

/// Whether the mob's box touches a liquid (`Level.containsAnyLiquid`).
fn box_in_liquid(env: &impl SpawnEnv, kind: MobKind, x: i32, y: i32, z: i32) -> bool {
    let height = kind.props().height.ceil() as i32;
    (y..y + height.max(1)).any(|by| get(env, x, by, z).is_some_and(|s| fluid_of(s) != Fluid::None))
}

/// `Level.noCollision` against entities: only those that `blocksBuilding` (boats, minecarts
/// and shulkers) stop a mob from spawning inside them.
fn building_blocked(store: &EntityStore, kind: MobKind, at: [i32; 3]) -> bool {
    let props = kind.props();
    let half = f64::from(props.width) / 2.0;
    let (cx, cz) = (f64::from(at[0]) + 0.5, f64::from(at[2]) + 0.5);
    let area = ferrite_math::AABB::new(
        cx - half,
        f64::from(at[1]),
        cz - half,
        cx + half,
        f64::from(at[1]) + f64::from(props.height),
        cz + half,
    );
    let mut blocked = false;
    store.query(area, |key| {
        if blocked
            || store
                .flags(key)
                .is_some_and(|flags| flags.has(Flags::REMOVED))
        {
            return;
        }
        blocked = store.data(key).is_some_and(|data| {
            data.boat.is_some()
                || data.minecart.is_some()
                || data
                    .mob
                    .as_ref()
                    .is_some_and(|m| m.kind == MobKind::Shulker)
        });
    });
    blocked
}

/// `NaturalSpawner.getRandomPosWithin`: a random block of the chunk between the world floor
/// and one above the column's surface.
fn random_pos(
    env: &impl SpawnEnv,
    cx: i32,
    cz: i32,
    min_y: i32,
    rng: &mut Rng,
) -> Option<[i32; 3]> {
    let x = cx * 16 + rng.next_int(16);
    let z = cz * 16 + rng.next_int(16);
    let top = env.height(x, z)? + 1;
    if top < min_y {
        return None;
    }
    let y = min_y + rng.next_int(top - min_y + 1);
    (y > min_y).then_some([x, y, z])
}

struct Cycle<'a, E: SpawnEnv> {
    store: &'a EntityStore,
    env: &'a E,
    params: &'a PassParams<'a>,
    state: SpawnState,
    out: Vec<EntityRecord>,
}

/// One tick of natural spawning over `params.chunks`; the caller inserts the returned mobs.
pub fn spawn_pass(
    store: &EntityStore,
    env: &impl SpawnEnv,
    params: &PassParams<'_>,
    rng: &mut Rng,
) -> Vec<EntityRecord> {
    if params.players.is_empty() || (!params.friendlies && !params.enemies) {
        return Vec::new();
    }
    let persistent_tick = params.game_time.rem_euclid(PERSISTENT_INTERVAL) == 0;
    let mut cycle = Cycle {
        store,
        env,
        params,
        state: SpawnState::new(store, params.players, params.other_counts),
        out: Vec::new(),
    };
    let categories: Vec<Category> = Category::ALL
        .into_iter()
        .filter(|category| {
            (params.friendlies || !category.is_friendly())
                && (params.enemies || category.is_friendly())
                && (persistent_tick || !category.is_persistent())
        })
        .collect();
    if categories
        .iter()
        .all(|c| !cycle.state.global_ok(*c, params.spawnable_chunks))
    {
        return Vec::new();
    }
    for &(cx, cz) in params.chunks {
        for &category in &categories {
            if !cycle.state.global_ok(category, params.spawnable_chunks)
                || !cycle.state.local_ok(params.players, category, cx, cz)
            {
                continue;
            }
            let Some(start) = random_pos(env, cx, cz, params.min_y, rng) else {
                continue;
            };
            cycle.category_at(category, (cx, cz), start, rng);
        }
    }
    cycle.out
}

impl<E: SpawnEnv> Cycle<'_, E> {
    fn nearest_player_sq(&self, x: f64, y: f64, z: f64) -> Option<f64> {
        self.params
            .players
            .iter()
            .map(|p| {
                let (dx, dy, dz) = (p.x - x, p.y - y, p.z - z);
                dx * dx + dy * dy + dz * dz
            })
            .fold(None, |best: Option<f64>, d| {
                Some(best.map_or(d, |b| b.min(d)))
            })
    }

    fn table(&self, category: Category, x: i32, y: i32, z: i32) -> Option<Vec<SpawnEntry>> {
        if let Some(over) = self.env.structure_spawns(category, x, y, z) {
            return Some(over.to_vec());
        }
        match self.env.biome_spawns(category, x, y, z) {
            Some(list) => Some(list.to_vec()),
            None if self.env.biome(x, y, z).is_none() => Some(fallback_table(category).to_vec()),
            None => None,
        }
    }

    /// `NaturalSpawner.spawnCategoryForPosition`.
    fn category_at(
        &mut self,
        category: Category,
        chunk: (i32, i32),
        start: [i32; 3],
        rng: &mut Rng,
    ) {
        let [sx, y, sz] = start;
        let Some(start_state) = get(self.env, sx, y, sz) else {
            return;
        };
        if props(start_state).is_some_and(|p| p.is_redstone_conductor) {
            return;
        }
        let mut count = 0;
        for _ in 0..3 {
            let (mut x, mut z) = (sx, sz);
            let mut max = (rng.next_f32() * 4.0).ceil() as i32;
            let mut chosen: Option<SpawnEntry> = None;
            let mut group_size = 0;
            let mut school_leader: Option<uuid::Uuid> = None;
            let mut i = 0;
            while i < max {
                i += 1;
                x += rng.next_int(6) - rng.next_int(6);
                z += rng.next_int(6) - rng.next_int(6);
                let (xx, zz) = (f64::from(x) + 0.5, f64::from(z) + 0.5);
                let Some(dist_sq) = self.nearest_player_sq(xx, f64::from(y), zz) else {
                    continue;
                };
                if !self.right_distance(chunk, x, y, z, dist_sq) {
                    continue;
                }
                let entry = match chosen {
                    Some(entry) => entry,
                    None => {
                        let Some(table) = self.table(category, x, y, z) else {
                            break;
                        };
                        let Some(entry) = pick(&table, rng) else {
                            break;
                        };
                        max = entry.min + rng.next_int(1 + entry.max - entry.min);
                        i = 0;
                        chosen = Some(entry);
                        entry
                    }
                };
                let kind = entry.kind;
                if !self.valid_for_type(kind, [x, y, z], dist_sq, rng)
                    || !self.valid_for_mob(kind, [x, y, z], dist_sq)
                {
                    continue;
                }
                let pos = Vec3::new(xx, f64::from(y), zz);
                let mut record = mob::new_mob_with_difficulty(kind, pos, rng, self.params.hard);
                if let Some(mob) = record.data.mob.as_mut() {
                    mob.despawns = removes_when_far_away(kind);
                }
                maybe_baby(&mut record, group_size, rng);
                join_school(&mut record, &mut school_leader);
                self.after_spawn(kind, category, [x, y, z]);
                self.out.push(record);
                count += 1;
                group_size += 1;
                if count >= max_cluster_size(kind) {
                    return;
                }
                if kind == MobKind::TropicalFish && group_size >= max_cluster_size(kind) {
                    break;
                }
            }
        }
    }

    /// `isRightDistanceToPlayerAndSpawnPoint`.
    fn right_distance(&self, chunk: (i32, i32), x: i32, y: i32, z: i32, dist_sq: f64) -> bool {
        if dist_sq <= MIN_DISTANCE_SQ {
            return false;
        }
        if let Some(sp) = self.params.spawn_point {
            let (dx, dy, dz) = (
                f64::from(x) + 0.5 - sp[0],
                f64::from(y) - sp[1],
                f64::from(z) + 0.5 - sp[2],
            );
            if dx * dx + dy * dy + dz * dz < MIN_DISTANCE_SQ {
                return false;
            }
        }
        let here = (x.div_euclid(16), z.div_euclid(16));
        here == chunk || self.env.can_spawn_in_chunk(here.0, here.1)
    }

    /// `isValidSpawnPostitionForType` plus the spawn-cost filter.
    fn valid_for_type(&mut self, kind: MobKind, at: [i32; 3], dist_sq: f64, rng: &mut Rng) -> bool {
        let props = kind.props();
        let Some(category) = category_of(kind) else {
            return false;
        };
        let despawn = category.despawn_distance();
        if !props.can_spawn_far_from_player && dist_sq > despawn * despawn {
            return false;
        }
        let [x, y, z] = at;
        if !placement_ok(self.env, kind, x, y, z)
            || !spawn_rules(self.env, kind, self.params, at, rng)
            || !box_free(self.env, kind, x, y, z)
        {
            return false;
        }
        if has_possible_cost(kind)
            && let Some(cost) = self.env.spawn_cost(kind, x, y, z)
        {
            self.state.ensure_charges(self.store, self.env);
            if self.state.energy_change(at, cost.charge) > cost.energy_budget {
                return false;
            }
        }
        true
    }

    /// `isValidPositionForMob`: the mob would not despawn at once, and nothing obstructs it.
    fn valid_for_mob(&self, kind: MobKind, at: [i32; 3], dist_sq: f64) -> bool {
        let Some(category) = category_of(kind) else {
            return false;
        };
        let despawn = category.despawn_distance();
        if dist_sq > despawn * despawn && removes_when_far_away(kind) {
            return false;
        }
        (placement_of(kind) != Placement::OnGround
            || !box_in_liquid(self.env, kind, at[0], at[1], at[2]))
            && !building_blocked(self.store, kind, at)
    }

    /// `SpawnState.afterSpawn`: count the mob and add its spawn-cost charge.
    fn after_spawn(&mut self, kind: MobKind, category: Category, at: [i32; 3]) {
        self.state
            .add_mob(self.params.players, category, at[0] >> 4, at[2] >> 4);
        if has_possible_cost(kind)
            && let Some(cost) = self.env.spawn_cost(kind, at[0], at[1], at[2])
        {
            self.state.ensure_charges(self.store, self.env);
            if let Some(charges) = self.state.charges.as_mut() {
                charges.push((at, cost.charge));
            }
        }
    }
}

/// `NaturalSpawner.spawnMobsForChunkGeneration`: the passive animals a chunk gets when it is
/// first generated. `probability` is the biome's `creature_world_gen_spawn_probability`; each
/// roll below it picks a creature entry and places its group on the chunk's top blocks.
pub fn chunk_generation_spawns(
    env: &impl SpawnEnv,
    chunk: (i32, i32),
    rng: &mut Rng,
    hard: bool,
) -> Vec<EntityRecord> {
    let (min_x, min_z) = (chunk.0 * 16, chunk.1 * 16);
    let probe = (min_x, min_z);
    let Some(table) = env
        .biome_spawns(Category::Creature, probe.0, 64, probe.1)
        .map(<[SpawnEntry]>::to_vec)
        .or_else(|| {
            env.biome(probe.0, 64, probe.1)
                .is_none()
                .then(|| fallback_table(Category::Creature).to_vec())
        })
        .filter(|table| !table.is_empty())
    else {
        return Vec::new();
    };
    let probability = env.creature_world_gen_probability(probe.0, 64, probe.1);
    let params = PassParams {
        players: &[],
        chunks: &[],
        spawnable_chunks: 0,
        game_time: 0,
        friendlies: true,
        enemies: false,
        peaceful: false,
        hard,
        spawn_point: None,
        min_y: 0,
        other_counts: [0; 7],
    };
    let mut out = Vec::new();
    while rng.next_f32() < probability {
        let Some(entry) = pick(&table, rng) else {
            continue;
        };
        let count = entry.min + rng.next_int(1 + entry.max - entry.min);
        let (start_x, start_z) = (min_x + rng.next_int(16), min_z + rng.next_int(16));
        let (mut x, mut z) = (start_x, start_z);
        let kind = entry.kind;
        let width = f64::from(kind.props().width);
        let mut group_len = 0;
        for _ in 0..count {
            let mut placed = false;
            for _ in 0..4 {
                if placed {
                    break;
                }
                let Some(top) = env.height_no_leaves(x, z) else {
                    break;
                };
                let at = [x, top, z];
                if placement_ok(env, kind, x, top, z) {
                    let dx = f64::from(x).clamp(
                        f64::from(min_x) + width / 2.0,
                        f64::from(min_x + 16) - width / 2.0,
                    );
                    let dz = f64::from(z).clamp(
                        f64::from(min_z) + width / 2.0,
                        f64::from(min_z + 16) - width / 2.0,
                    );
                    let (bx, bz) = (dx.floor() as i32, dz.floor() as i32);
                    if box_free(env, kind, bx, top, bz)
                        && spawn_rules(env, kind, &params, [bx, top, bz], rng)
                        && (placement_of(kind) != Placement::OnGround
                            || !box_in_liquid(env, kind, at[0], at[1], at[2]))
                    {
                        let pos = Vec3::new(dx, f64::from(top), dz);
                        let mut record = mob::new_mob_with_difficulty(kind, pos, rng, hard);
                        if let Some(mob) = record.data.mob.as_mut() {
                            mob.despawns = removes_when_far_away(kind);
                        }
                        maybe_baby(&mut record, group_len, rng);
                        group_len += 1;
                        out.push(record);
                        placed = true;
                    }
                }
                x += rng.next_int(5) - rng.next_int(5);
                z += rng.next_int(5) - rng.next_int(5);
                while x < min_x || x >= min_x + 16 || z < min_z || z >= min_z + 16 {
                    x = start_x + rng.next_int(5) - rng.next_int(5);
                    z = start_z + rng.next_int(5) - rng.next_int(5);
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::physics::BlockGetter;

    const AIR: u16 = 0;

    fn state(name: &str) -> u16 {
        ferrite_data::blocks::state_id(name, &[]).expect("block exists")
    }

    /// A flat world: `floor_y` is the top solid layer, everything above is air.
    struct Flat {
        floor: u16,
        floor_y: i32,
        light: u8,
        sky: u8,
        biome: Option<&'static str>,
        table: Vec<SpawnEntry>,
        water_to: i32,
    }

    impl Flat {
        fn new(floor: &str) -> Self {
            Self {
                floor: state(floor),
                floor_y: 63,
                light: 15,
                sky: 15,
                biome: None,
                table: Vec::new(),
                water_to: i32::MIN,
            }
        }
    }

    impl BlockGetter for Flat {
        fn block_state(&self, _x: i32, y: i32, _z: i32) -> Option<u16> {
            Some(if y <= self.floor_y {
                self.floor
            } else if y <= self.water_to {
                state("minecraft:water")
            } else {
                AIR
            })
        }
    }

    impl SpawnEnv for Flat {
        fn light(&self, _x: i32, _y: i32, _z: i32) -> u8 {
            self.light
        }
        fn sky_light(&self, _x: i32, _y: i32, _z: i32) -> u8 {
            self.sky
        }
        fn block_light(&self, _x: i32, _y: i32, _z: i32) -> u8 {
            0
        }
        fn height(&self, _x: i32, _z: i32) -> Option<i32> {
            Some(self.floor_y.max(self.water_to) + 1)
        }
        fn biome(&self, _x: i32, _y: i32, _z: i32) -> Option<String> {
            self.biome.map(str::to_owned)
        }
        fn biome_spawns(
            &self,
            category: Category,
            _x: i32,
            _y: i32,
            _z: i32,
        ) -> Option<&[SpawnEntry]> {
            (self.biome.is_some() && category == Category::Creature)
                .then_some(self.table.as_slice())
        }
    }

    fn chunk_grid(radius: i32) -> Vec<(i32, i32)> {
        let mut out = Vec::new();
        for cx in -radius..=radius {
            for cz in -radius..=radius {
                out.push((cx, cz));
            }
        }
        out
    }

    fn params<'a>(players: &'a [Vec3], chunks: &'a [(i32, i32)], game_time: i64) -> PassParams<'a> {
        PassParams {
            players,
            chunks,
            spawnable_chunks: chunks.len().max(SPAWN_CHUNK_AREA),
            game_time,
            friendlies: true,
            enemies: true,
            peaceful: false,
            hard: false,
            spawn_point: None,
            min_y: -64,
            other_counts: [0; 7],
        }
    }

    fn run(env: &Flat, game_time: i64, ticks: usize) -> Vec<EntityRecord> {
        let players = [Vec3::new(0.5, 64.0, 0.5)];
        let chunks = chunk_grid(7);
        let mut rng = Rng::new(7);
        let mut all = Vec::new();
        let mut store = EntityStore::default();
        for tick in 0..ticks as i64 {
            let found = spawn_pass(
                &store,
                env,
                &params(&players, &chunks, game_time + tick),
                &mut rng,
            );
            for record in found {
                all.push(record.clone());
                store.insert(record);
            }
        }
        all
    }

    fn kinds(records: &[EntityRecord]) -> Vec<MobKind> {
        records
            .iter()
            .filter_map(|r| r.data.mob.as_ref().map(|m| m.kind))
            .collect()
    }

    fn count_in(records: &[EntityRecord], category: Category) -> usize {
        kinds(records)
            .into_iter()
            .filter(|k| category_of(*k) == Some(category))
            .count()
    }

    #[test]
    fn category_caps_and_flags_match_vanilla() {
        assert_eq!(Category::Monster.cap(), 70);
        assert_eq!(Category::Creature.cap(), 10);
        assert_eq!(Category::Ambient.cap(), 15);
        assert_eq!(Category::Axolotls.cap(), 5);
        assert_eq!(Category::WaterCreature.cap(), 5);
        assert_eq!(Category::UndergroundWaterCreature.cap(), 5);
        assert_eq!(Category::WaterAmbient.cap(), 20);
        assert_eq!(Category::WaterAmbient.despawn_distance(), 64.0);
        assert!(Category::Creature.is_persistent() && !Category::Ambient.is_persistent());
        assert!(!Category::Monster.is_friendly());
        assert_eq!(category_of(MobKind::Bat), Some(Category::Ambient));
        assert_eq!(
            category_of(MobKind::GlowSquid),
            Some(Category::UndergroundWaterCreature)
        );
        assert_eq!(category_of(MobKind::Villager), None);
    }

    #[test]
    fn creatures_only_spawn_on_the_400_tick_cycle() {
        let env = Flat::new("minecraft:grass_block");
        assert_eq!(count_in(&run(&env, 1, 1), Category::Creature), 0);
        assert!(
            count_in(&run(&env, 400, 1), Category::Creature) > 0,
            "the persistent category spawns on game time % 400 == 0"
        );
    }

    #[test]
    fn animals_need_grass_and_light_and_the_global_cap_holds() {
        let stone = Flat::new("minecraft:stone");
        assert_eq!(
            count_in(&run(&stone, 400, 1), Category::Creature),
            0,
            "stone is not animals_spawnable_on"
        );
        let mut dark = Flat::new("minecraft:grass_block");
        dark.light = 4;
        dark.sky = 0;
        assert_eq!(
            count_in(&run(&dark, 400, 1), Category::Creature),
            0,
            "animals need light above eight"
        );
        let grass = Flat::new("minecraft:grass_block");
        // Spawns accumulate in the store across passes, so the cap must stop them at 10.
        let creatures = count_in(&run(&grass, 400, 1), Category::Creature);
        assert!(creatures > 0);
        assert!(
            creatures <= Category::Creature.cap() + 3,
            "one pass may overshoot by its last cluster only: {creatures}"
        );
    }

    #[test]
    fn monsters_spawn_only_in_the_dark_and_never_within_24_blocks() {
        let mut dark = Flat::new("minecraft:stone");
        dark.light = 0;
        dark.sky = 0;
        let spawned = run(&dark, 1, 3);
        let monsters: Vec<_> = spawned
            .iter()
            .filter(|r| r.data.mob.as_ref().is_some_and(|m| m.kind.is_hostile()))
            .collect();
        assert!(!monsters.is_empty());
        for record in &monsters {
            let dx = record.pos.x - 0.5;
            let dy = record.pos.y - 64.0;
            let dz = record.pos.z - 0.5;
            assert!(dx * dx + dy * dy + dz * dz > MIN_DISTANCE_SQ);
        }
        let lit = Flat::new("minecraft:stone");
        assert_eq!(
            count_in(&run(&lit, 1, 3), Category::Monster),
            0,
            "sky light 15 never passes the random sky-light test"
        );
    }

    #[test]
    fn the_biome_table_decides_the_kind() {
        let mut env = Flat::new("minecraft:grass_block");
        env.biome = Some("minecraft:test");
        env.table = vec![SpawnEntry {
            kind: MobKind::Wolf,
            weight: 1,
            min: 4,
            max: 4,
        }];
        let found = kinds(&run(&env, 400, 1));
        assert!(found.contains(&MobKind::Wolf));
        assert!(
            found
                .iter()
                .filter(|k| category_of(**k) == Some(Category::Creature))
                .all(|k| *k == MobKind::Wolf)
        );
    }

    #[test]
    fn peaceful_and_disabled_categories_spawn_nothing() {
        let mut dark = Flat::new("minecraft:stone");
        dark.light = 0;
        dark.sky = 0;
        let players = [Vec3::new(0.5, 64.0, 0.5)];
        let chunks = chunk_grid(7);
        let store = EntityStore::default();
        let mut p = params(&players, &chunks, 1);
        p.enemies = false;
        p.peaceful = true;
        let mut rng = Rng::new(3);
        let found = spawn_pass(&store, &dark, &p, &mut rng);
        assert!(
            found
                .iter()
                .all(|r| r.data.mob.as_ref().is_none_or(|m| !m.kind.is_hostile()))
        );
        p.friendlies = false;
        assert!(spawn_pass(&store, &dark, &p, &mut rng).is_empty());
        let none: [Vec3; 0] = [];
        let p = params(&none, &chunks, 400);
        assert!(spawn_pass(&store, &dark, &p, &mut rng).is_empty());
    }

    #[test]
    fn the_cluster_size_overrides_follow_vanilla() {
        assert_eq!(max_cluster_size(MobKind::Zombie), 4);
        assert_eq!(max_cluster_size(MobKind::Horse), 6);
        assert_eq!(max_cluster_size(MobKind::Wolf), 8);
        assert_eq!(max_cluster_size(MobKind::Ghast), 1);
        assert_eq!(max_cluster_size(MobKind::Salmon), 5);
        assert_eq!(max_cluster_size(MobKind::Cod), 8);
    }

    #[test]
    fn animals_are_not_removed_when_far_but_monsters_and_fish_are() {
        assert!(!removes_when_far_away(MobKind::Cow));
        assert!(!removes_when_far_away(MobKind::Wolf));
        assert!(removes_when_far_away(MobKind::Zombie));
        assert!(removes_when_far_away(MobKind::Bat));
        assert!(removes_when_far_away(MobKind::Squid));
        assert!(removes_when_far_away(MobKind::Cod));
    }

    #[test]
    fn slime_chunks_are_about_one_in_ten_and_deterministic() {
        let count = (-30..30)
            .flat_map(|x| (-30..30).map(move |z| (x, z)))
            .filter(|(x, z)| is_slime_chunk(12345, *x, *z))
            .count();
        assert!(
            (250..470).contains(&count),
            "about 10% of 3600 chunks: {count}"
        );
        assert_eq!(is_slime_chunk(12345, 4, 9), is_slime_chunk(12345, 4, 9));
        // `new Random(0).nextInt(10)` is 0 in Java.
        assert_eq!(java_next_int(0, 10), 0);
    }

    #[test]
    fn chunk_generation_places_groups_inside_the_chunk_on_grass() {
        let env = Flat::new("minecraft:grass_block");
        let mut rng = Rng::new(11);
        let mut total = 0;
        for cx in 0..200 {
            let found = chunk_generation_spawns(&env, (cx, -3), &mut rng, false);
            for record in &found {
                assert!(
                    record.pos.x >= f64::from(cx * 16) && record.pos.x <= f64::from(cx * 16 + 16)
                );
                assert!(record.pos.z >= -48.0 && record.pos.z <= -32.0);
                assert_eq!(record.pos.y, 64.0);
                assert!(
                    record
                        .data
                        .mob
                        .as_ref()
                        .is_some_and(|m| !m.kind.is_hostile())
                );
            }
            total += found.len();
        }
        assert!(total > 0, "a 10% roll over 200 chunks places animals");
        let stone = Flat::new("minecraft:stone");
        assert!(chunk_generation_spawns(&stone, (0, 0), &mut rng, false).is_empty());
    }

    #[test]
    fn later_group_members_may_spawn_as_babies_and_the_first_never_does() {
        let mut rng = Rng::new(5);
        let mut first = mob::new_mob(MobKind::Cow, Vec3::new(0.5, 64.0, 0.5), &mut rng);
        for _ in 0..200 {
            maybe_baby(&mut first, 0, &mut rng);
        }
        assert_eq!(first.data.mob.as_ref().unwrap().age, 0);
        let babies = (0..2000)
            .filter(|_| {
                let mut cow = mob::new_mob(MobKind::Cow, Vec3::new(0.5, 64.0, 0.5), &mut rng);
                maybe_baby(&mut cow, 1, &mut rng);
                cow.data.mob.as_ref().unwrap().age == crate::breed::BABY_AGE
            })
            .count();
        assert!((60..140).contains(&babies), "about 5% of 2000: {babies}");
        let mut zombie = mob::new_mob(MobKind::Zombie, Vec3::new(0.5, 64.0, 0.5), &mut rng);
        maybe_baby(&mut zombie, 3, &mut rng);
        assert_eq!(
            zombie.data.mob.as_ref().unwrap().age,
            0,
            "only animals use it"
        );
    }

    #[test]
    fn mobs_in_other_regions_count_towards_the_global_cap() {
        let mut rng = Rng::new(3);
        let mut store = EntityStore::default();
        store.insert(mob::new_mob(
            MobKind::Zombie,
            Vec3::new(0.5, 64.0, 0.5),
            &mut rng,
        ));
        assert_eq!(census(&store)[Category::Monster.index()], 1);
        let mut other = [0; 7];
        other[Category::Monster.index()] = 70;
        let state = SpawnState::new(&store, &[], other);
        assert_eq!(state.global[Category::Monster.index()], 71);
        assert!(!state.global_ok(Category::Monster, SPAWN_CHUNK_AREA));
        assert!(
            SpawnState::new(&store, &[], [0; 7]).global_ok(Category::Monster, SPAWN_CHUNK_AREA)
        );
    }

    #[test]
    fn a_fish_group_follows_its_first_member() {
        let mut rng = Rng::new(6);
        let mut leader = None;
        let mut fish: Vec<_> = (0..3)
            .map(|_| mob::new_mob(MobKind::Cod, Vec3::new(0.5, 40.0, 0.5), &mut rng))
            .collect();
        for record in &mut fish {
            join_school(record, &mut leader);
        }
        let lead = fish[0].data.uuid;
        assert_eq!(leader, Some(lead));
        assert_eq!(fish[0].data.mob.as_ref().unwrap().school_leader, None);
        assert_eq!(fish[1].data.mob.as_ref().unwrap().school_leader, Some(lead));
        assert_eq!(fish[2].data.mob.as_ref().unwrap().school_leader, Some(lead));
        let mut cow = mob::new_mob(MobKind::Cow, Vec3::new(0.5, 64.0, 0.5), &mut rng);
        let mut none = None;
        join_school(&mut cow, &mut none);
        assert_eq!(none, None, "only schooling fish form schools");
    }

    #[test]
    fn squid_and_dolphins_can_spawn_as_babies_like_ageable_water_creatures() {
        let mut rng = Rng::new(9);
        for kind in [MobKind::Squid, MobKind::Dolphin] {
            let babies = (0..2000)
                .filter(|_| {
                    let mut m = mob::new_mob(kind, Vec3::new(0.5, 40.0, 0.5), &mut rng);
                    maybe_baby(&mut m, 1, &mut rng);
                    m.data.mob.as_ref().unwrap().age == crate::breed::BABY_AGE
                })
                .count();
            assert!((60..140).contains(&babies), "{kind:?}: {babies}");
        }
    }

    #[test]
    fn boats_minecarts_and_shulkers_block_a_spawn_but_other_mobs_do_not() {
        let mut rng = Rng::new(4);
        let mut store = EntityStore::default();
        let at = [10, 64, 10];
        let pos = Vec3::new(10.5, 64.0, 10.5);
        assert!(!building_blocked(&store, MobKind::Zombie, at));
        store.insert(mob::new_mob(MobKind::Cow, pos, &mut rng));
        assert!(
            !building_blocked(&store, MobKind::Zombie, at),
            "a cow does not block"
        );
        store.insert(crate::vehicle::new_minecart("minecraft:minecart", pos).unwrap());
        assert!(building_blocked(&store, MobKind::Zombie, at));
        assert!(!building_blocked(&store, MobKind::Zombie, [40, 64, 10]));
        let mut boats = EntityStore::default();
        boats.insert(crate::vehicle::new_boat("minecraft:oak_boat", pos, 0.0).unwrap());
        assert!(building_blocked(&boats, MobKind::Zombie, at));
        let mut shulkers = EntityStore::default();
        shulkers.insert(mob::new_mob(MobKind::Shulker, pos, &mut rng));
        assert!(building_blocked(&shulkers, MobKind::Zombie, at));
    }

    #[test]
    fn persistent_named_and_leashed_mobs_do_not_count_towards_the_caps_or_despawn() {
        let mut rng = Rng::new(2);
        let mut store = EntityStore::default();
        let plain = store.insert(mob::new_mob(
            MobKind::Zombie,
            Vec3::new(200.5, 64.0, 0.5),
            &mut rng,
        ));
        let mut persistent = mob::new_mob(MobKind::Zombie, Vec3::new(200.5, 64.0, 0.5), &mut rng);
        persistent.data.mob.as_mut().unwrap().persistent = true;
        let persistent = store.insert(persistent);
        let mut named = mob::new_mob(MobKind::Zombie, Vec3::new(200.5, 64.0, 0.5), &mut rng);
        named.data.custom_name = Some("Bob".into());
        let named = store.insert(named);
        let players = [Vec3::new(0.5, 64.0, 0.5)];
        let state = SpawnState::new(&store, &players, [0; 7]);
        assert_eq!(
            state.global[Category::Monster.index()],
            1,
            "only the plain zombie counts"
        );
        let far = [Vec3::new(0.5, 64.0, 0.5)];
        assert!(mob::check_despawn(&mut store, plain, &far, false, &mut rng));
        assert!(!mob::check_despawn(
            &mut store, persistent, &far, false, &mut rng
        ));
        assert!(!mob::check_despawn(
            &mut store, named, &far, false, &mut rng
        ));
    }
}
