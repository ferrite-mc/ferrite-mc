//! Block layouts of the end: the exit portal podium the dragon leaves behind and the end
//! gateways that lead to the outer islands.
//!
//! These are pure functions from a position to the blocks vanilla places; the fight state machine
//! and the entities live elsewhere.

use ferrite_data::blocks::{default_state, state_id};
use ferrite_entity::EntityData;
use ferrite_protocol::packets::play::MetaValue;

const BEDROCK: &str = "minecraft:bedrock";
const END_STONE: &str = "minecraft:end_stone";
const END_PORTAL: &str = "minecraft:end_portal";
const END_GATEWAY: &str = "minecraft:end_gateway";
const DRAGON_EGG: &str = "minecraft:dragon_egg";
const IRON_BARS: &str = "minecraft:iron_bars";
const WALL_TORCH: &str = "minecraft:wall_torch";

/// Radius of the circle of end gateways around the main island, and their height.
pub const GATEWAY_RADIUS: f64 = 96.0;
pub const GATEWAY_Y: i32 = 75;
/// How many gateways a fight can open before the ring repeats.
pub const GATEWAY_COUNT: u32 = 20;
/// Vanilla `TheEndGatewayBlockEntity.SPAWN_TIME`: the client renders the magenta creation beam
/// while the gateway's `Age` (a long) is below this value.
pub const GATEWAY_SPAWN_TICKS: i64 = 200;

/// The four vanilla `DragonRespawnStage`s. `End` is represented by `respawn_stage: None`
/// after [`FightState::finish_respawn`] has run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RespawnStage {
    Start,
    PreparingToSummonPillars,
    SummoningPillars,
    SummoningDragon,
}

impl RespawnStage {
    /// Vanilla's serialized stage name (`DragonRespawnStage.getSerializedName`).
    pub fn name(self) -> &'static str {
        match self {
            Self::Start => "start",
            Self::PreparingToSummonPillars => "preparing_to_summon_pillars",
            Self::SummoningPillars => "summoning_pillars",
            Self::SummoningDragon => "summoning_dragon",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "start" => Self::Start,
            "preparing_to_summon_pillars" => Self::PreparingToSummonPillars,
            "summoning_pillars" => Self::SummoningPillars,
            "summoning_dragon" => Self::SummoningDragon,
            _ => return None,
        })
    }
}

/// What the server remembers of the fight while it runs.
#[derive(Debug, Clone, Default)]
pub struct FightState {
    /// The dragon was spawned, or an earlier fight already ended with the exit portal.
    pub started: bool,
    /// A dragon already died in this world: later kills give less experience.
    pub killed: bool,
    /// Gateways opened so far; each kill opens the next one of the ring.
    pub gateways: u32,
    /// Spike numbers whose crystal was already placed (or that have none).
    pub crystals: std::collections::BTreeSet<u8>,
    /// Spike numbers that get a guarded iron-bar cage. Recomputed by the origin region; not
    /// persisted because it follows the generated spike heights.
    pub guarded: std::collections::BTreeSet<u8>,
    /// A dragon is flying (spawned or respawned and not dead yet).
    pub dragon_alive: bool,
    /// The staged four-crystal respawn in flight, if any.
    pub respawn_stage: Option<RespawnStage>,
    /// Ticks spent in [`FightState::respawn_stage`], vanilla `respawnTime`.
    pub respawn_ticks: u32,
    /// The exit portal's y level, remembered after the portal is removed during the sequence.
    pub exit_portal_level: Option<i32>,
    /// The file was read (or found missing) already.
    pub loaded: bool,
    /// What the file holds right now, so only a change is written.
    pub on_disk: Option<Saved>,
}

/// The part of the fight that survives a restart (`ender_dragon_fight.dat`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Saved {
    pub started: bool,
    pub killed: bool,
    pub dragon_alive: bool,
    pub gateways: u32,
    pub crystals: Vec<u8>,
    pub respawn_stage: Option<RespawnStage>,
    pub respawn_ticks: u32,
    pub exit_portal_level: Option<i32>,
}

impl Saved {
    pub fn to_nbt(&self) -> ferrite_nbt::Compound {
        use ferrite_nbt::Tag;
        let mut c = ferrite_nbt::Compound::new();
        c.insert("started".into(), Tag::Byte(i8::from(self.started)));
        c.insert("previously_killed".into(), Tag::Byte(i8::from(self.killed)));
        c.insert(
            "dragon_alive".into(),
            Tag::Byte(i8::from(self.dragon_alive)),
        );
        if let Some(stage) = self.respawn_stage {
            c.insert("respawn_stage".into(), Tag::String(stage.name().into()));
        }
        c.insert(
            "respawn_time".into(),
            Tag::Int(i32::try_from(self.respawn_ticks).unwrap_or(i32::MAX)),
        );
        if let Some(level) = self.exit_portal_level {
            c.insert("exit_portal_level".into(), Tag::Int(level));
        }
        c.insert(
            "gateways_opened".into(),
            Tag::Int(self.gateways.min(GATEWAY_COUNT) as i32),
        );
        c.insert(
            "crystals".into(),
            Tag::ByteArray(self.crystals.iter().map(|&n| n as i8).collect()),
        );
        c
    }

    pub fn from_nbt(c: &ferrite_nbt::Compound) -> Option<Self> {
        use ferrite_nbt::Tag;
        let flag = |key| matches!(c.get(key), Some(Tag::Byte(b)) if *b != 0);
        Some(Self {
            started: flag("started"),
            killed: flag("previously_killed"),
            dragon_alive: flag("dragon_alive"),
            respawn_stage: match c.get("respawn_stage") {
                Some(Tag::String(name)) => RespawnStage::from_name(name),
                _ => None,
            },
            respawn_ticks: match c.get("respawn_time") {
                Some(Tag::Int(ticks)) if *ticks >= 0 => *ticks as u32,
                _ => 0,
            },
            exit_portal_level: match c.get("exit_portal_level") {
                Some(Tag::Int(level)) => Some(*level),
                _ => None,
            },
            gateways: match c.get("gateways_opened") {
                Some(Tag::Int(n)) => u32::try_from(*n).ok()?.min(GATEWAY_COUNT),
                _ => 0,
            },
            crystals: match c.get("crystals") {
                Some(Tag::ByteArray(list)) => list.iter().map(|&n| n as u8).collect(),
                _ => Vec::new(),
            },
        })
    }
}

impl FightState {
    /// Starts vanilla's four-crystal respawn. The caller has already verified the layout.
    pub fn begin_respawn(&mut self, exit_portal_level: i32) -> bool {
        if !self.killed || self.dragon_alive || self.respawn_stage.is_some() {
            return false;
        }
        self.respawn_stage = Some(RespawnStage::Start);
        self.respawn_ticks = 0;
        self.exit_portal_level = Some(exit_portal_level);
        self.crystals.clear();
        true
    }

    /// Vanilla `abortRespawnSequence`: stop the animation without spawning a dragon.
    pub fn abort_respawn(&mut self) {
        self.respawn_stage = None;
        self.respawn_ticks = 0;
    }

    /// Vanilla `setRespawnStage(END)`: the dragon exists and the fight is running again.
    pub fn finish_respawn(&mut self) {
        self.respawn_stage = None;
        self.respawn_ticks = 0;
        self.dragon_alive = true;
    }

    /// Advances one vanilla stage tick. The returned actions are applied by the region; the state
    /// machine itself never spawns entities or sends packets.
    pub fn tick_respawn(&mut self) -> Vec<RespawnAction> {
        let Some(stage) = self.respawn_stage else {
            return Vec::new();
        };
        let time = self.respawn_ticks;
        let mut actions = Vec::new();
        match stage {
            RespawnStage::Start => {
                self.respawn_stage = Some(RespawnStage::PreparingToSummonPillars);
                self.respawn_ticks = 0;
                actions.push(RespawnAction::SetBeams(Some(RESPAWN_BEAM_TARGET)));
            }
            RespawnStage::PreparingToSummonPillars => {
                if time >= RESPAWN_PREPARING_TICKS {
                    self.respawn_stage = Some(RespawnStage::SummoningPillars);
                    self.respawn_ticks = 0;
                } else {
                    if matches!(time, 0 | 50 | 51 | 52 | 95) {
                        actions.push(RespawnAction::Roar);
                    }
                    self.respawn_ticks = time + 1;
                }
            }
            RespawnStage::SummoningPillars => {
                if time >= RESPAWN_PILLAR_TICKS {
                    self.respawn_stage = Some(RespawnStage::SummoningDragon);
                    self.respawn_ticks = 0;
                } else {
                    let index = (time / RESPAWN_PILLAR_INTERVAL) as u8;
                    if time.is_multiple_of(RESPAWN_PILLAR_INTERVAL) {
                        actions.push(RespawnAction::AimAtSpike { index });
                    } else if time % RESPAWN_PILLAR_INTERVAL == RESPAWN_PILLAR_INTERVAL - 1 {
                        actions.push(RespawnAction::RestoreSpike { index });
                    }
                    self.respawn_ticks = time + 1;
                }
            }
            RespawnStage::SummoningDragon => {
                if time >= RESPAWN_SUMMONING_TICKS {
                    self.respawn_stage = None;
                    self.respawn_ticks = 0;
                    actions.push(RespawnAction::SpawnDragon);
                } else {
                    if time == 0 {
                        actions.push(RespawnAction::SetBeams(Some(RESPAWN_BEAM_TARGET)));
                    } else if time < 5 || time == 80 {
                        actions.push(RespawnAction::Roar);
                    }
                    self.respawn_ticks = time + 1;
                }
            }
        }
        actions
    }

    /// Records and returns the next End gateway position. A fight opens each of the twenty
    /// vanilla gateways once; asking again after the ring is complete does not place duplicates.
    pub fn open_next_gateway(&mut self) -> Option<[i32; 3]> {
        if self.gateways >= GATEWAY_COUNT {
            self.gateways = GATEWAY_COUNT;
            return None;
        }
        let at = gateway_position(self.gateways);
        self.gateways += 1;
        Some(at)
    }

    pub fn saved(&self) -> Saved {
        Saved {
            started: self.started,
            killed: self.killed,
            dragon_alive: self.dragon_alive,
            gateways: self.gateways.min(GATEWAY_COUNT),
            crystals: self.crystals.iter().copied().collect(),
            respawn_stage: self.respawn_stage,
            respawn_ticks: self.respawn_ticks,
            exit_portal_level: self.exit_portal_level,
        }
    }

    pub fn restore(&mut self, saved: Saved) {
        self.started = saved.started;
        self.killed = saved.killed;
        self.dragon_alive = saved.dragon_alive;
        self.gateways = saved.gateways.min(GATEWAY_COUNT);
        self.crystals = saved.crystals.iter().copied().collect();
        self.respawn_stage = saved.respawn_stage;
        self.respawn_ticks = saved.respawn_ticks;
        self.exit_portal_level = saved.exit_portal_level;
        self.on_disk = Some(saved);
    }
}

/// How many obsidian spikes ring the main island, and how far from the centre they stand.
pub const SPIKE_COUNT: u8 = 10;
pub const SPIKE_RADIUS: f64 = 42.0;

/// The column of spike number `index`: ten evenly spaced around the world origin.
pub fn spike_column(index: u8) -> [i32; 2] {
    // `EndSpikeFeature.SpikeCacheLoader`: floored, like the terrain generator. Rounding missed
    // the bedrock top of most spikes, so they got no crystal.
    let angle = 2.0
        * (-std::f64::consts::PI
            + std::f64::consts::PI / f64::from(SPIKE_COUNT) * f64::from(index));
    [
        (SPIKE_RADIUS * angle.cos()).floor() as i32,
        (SPIKE_RADIUS * angle.sin()).floor() as i32,
    ]
}

/// Vanilla's default spike sizes are shuffled per world; the two shortest after the 76-block
/// spike are guarded by an iron-bar cage. `tops` must contain a height for all ten columns;
/// `None` means the chunk is not loaded and no decision is made yet.
pub fn guarded_spike_indices(tops: &[Option<i32>]) -> Vec<u8> {
    if tops.len() != usize::from(SPIKE_COUNT) || tops.iter().any(Option::is_none) {
        return Vec::new();
    }
    guarded_spike_indices_lenient(tops)
}

/// Vanilla's guarded pair when only part of the ring is loaded or a host world has no spike
/// podium in some columns. The tallest available column is skipped (vanilla's 76-block spike)
/// and the next two shortest are caged. At least three columns must be available so a single
/// unloaded column cannot silently cage the wrong pair.
pub fn guarded_spike_indices_lenient(tops: &[Option<i32>]) -> Vec<u8> {
    let mut heights: Vec<(i32, u8)> = tops
        .iter()
        .enumerate()
        .filter_map(|(index, top)| Some(((*top)?, u8::try_from(index).ok()?)))
        .collect();
    if heights.len() < 3 {
        return Vec::new();
    }
    heights.sort_by_key(|&(height, index)| (height, index));
    // The tallest column is vanilla's 76-block spike; the two shortest of the rest are caged.
    heights.pop();
    heights
        .into_iter()
        .take(2)
        .map(|(_, index)| index)
        .collect()
}

/// Vanilla `SpikeFeature`: the 73 iron bars around a guarded spike's crystal. The cage is a
/// 5x5 ring from the spike top to three blocks above it, with a solid lid.
pub fn spike_cage_blocks([x, top, z]: [i32; 3]) -> Vec<([i32; 3], u16)> {
    let mut blocks = Vec::new();
    for dx in -2_i32..=2 {
        for dz in -2_i32..=2 {
            for dy in 0_i32..=3 {
                let x_edge = dx.abs() == 2 || dy == 3;
                let z_edge = dz.abs() == 2 || dy == 3;
                if !x_edge && !z_edge {
                    continue;
                }
                let north = x_edge && dz != -2;
                let south = x_edge && dz != 2;
                let west = z_edge && dx != -2;
                let east = z_edge && dx != 2;
                let Some(state) = state_id(
                    IRON_BARS,
                    &[
                        ("north", bool_name(north)),
                        ("south", bool_name(south)),
                        ("west", bool_name(west)),
                        ("east", bool_name(east)),
                    ],
                ) else {
                    return Vec::new();
                };
                blocks.push(([x + dx, top + dy, z + dz], state));
            }
        }
    }
    blocks
}

fn bool_name(value: bool) -> &'static str {
    if value { "true" } else { "false" }
}

/// The highest non-air block of a column, or `None` for a column that is all air (the void).
/// `block` answers the state at a height, or `None` while the chunk is not loaded.
pub fn highest_solid(mut block: impl FnMut(i32) -> Option<u32>) -> Option<i32> {
    for y in (0..=255).rev() {
        if block(y)? != 0 {
            return Some(y);
        }
    }
    None
}

/// The highest solid block of a column: where the exit podium or a spike top stands. An empty
/// loaded column falls back to y 63, the island's approximate surface; an unloaded chunk stays
/// `None` so the caller can retry.
pub fn podium_floor(block: impl Fn(i32) -> Option<u32>) -> Option<i32> {
    for y in (0..=255).rev() {
        if block(y)? != 0 {
            return Some(y);
        }
    }
    Some(63)
}

/// The top of a spike column: its bedrock block. A guarded spike has the iron-bar cage's lid
/// three blocks higher, so the highest solid block is not the crystal's pedestal.
pub fn spike_top(block: impl Fn(i32) -> Option<u32>) -> Option<i32> {
    let highest = podium_floor(&block)?;
    let bedrock = ferrite_data::blocks::default_state("minecraft:bedrock").map(u32::from);
    (highest - 3..=highest)
        .rev()
        .find(|&y| block(y) == bedrock)
        .or(Some(highest))
}

/// Squared distance of a block from the podium centre, as `Vec3i.closerThan` measures it.
fn distance_squared(origin: [i32; 3], at: [i32; 3]) -> f64 {
    let d = [
        f64::from(at[0] - origin[0]),
        f64::from(at[1] - origin[1]),
        f64::from(at[2] - origin[2]),
    ];
    d[0] * d[0] + d[1] * d[1] + d[2] * d[2]
}

/// After a kill the podium becomes the exit portal. The dragon egg appears only on the very
/// first kill of the world (vanilla `EnderDragonFight.dragonKilled`); later kills leave no egg.
pub fn dragon_death_blocks(origin: [i32; 3], first_kill: bool) -> Vec<([i32; 3], u16)> {
    let mut blocks = podium_blocks(origin, true);
    if first_kill && let Some(egg) = dragon_egg() {
        blocks.push((egg_position(origin), egg));
    }
    blocks
}

/// Whether the exit portal must be put back: the fight is over, no respawn is running, and the
/// portal block at the remembered level is gone (a death in another region, or a save taken
/// between the fight state and the block writes).
pub fn needs_exit_portal(
    killed: bool,
    dragon_alive: bool,
    respawn_stage: Option<RespawnStage>,
    portal_present: bool,
) -> bool {
    killed && !dragon_alive && respawn_stage.is_none() && !portal_present
}

/// Vanilla `EndPodiumFeature`: the bedrock fountain around `origin`. With `active` the middle
/// layer is end portal, otherwise air (the dragon is alive, or the portal is not open yet).
pub fn podium_blocks(origin: [i32; 3], active: bool) -> Vec<([i32; 3], u16)> {
    let (Some(bedrock), Some(stone), Some(portal)) = (
        default_state(BEDROCK),
        default_state(END_STONE),
        default_state(END_PORTAL),
    ) else {
        return Vec::new();
    };
    let mut blocks = Vec::new();
    for x in origin[0] - 4..=origin[0] + 4 {
        for y in origin[1] - 1..=origin[1] + 32 {
            for z in origin[2] - 4..=origin[2] + 4 {
                let at = [x, y, z];
                let d2 = distance_squared(origin, at);
                let close = d2 < 2.5 * 2.5;
                if !(close || d2 < 3.5 * 3.5) {
                    continue;
                }
                let state = if y < origin[1] {
                    if close { bedrock } else { stone }
                } else if y > origin[1] {
                    0
                } else if !close {
                    bedrock
                } else if active {
                    portal
                } else {
                    0
                };
                blocks.push((at, state));
            }
        }
    }
    // The bedrock column in the middle, with a torch on each side of its third block.
    for up in 0..4 {
        blocks.push(([origin[0], origin[1] + up, origin[2]], bedrock));
    }
    for (dx, dz, facing) in [
        (0, -1, "north"),
        (0, 1, "south"),
        (-1, 0, "west"),
        (1, 0, "east"),
    ] {
        if let Some(torch) = state_id(WALL_TORCH, &[("facing", facing)]) {
            blocks.push(([origin[0] + dx, origin[1] + 2, origin[2] + dz], torch));
        }
    }
    blocks
}

/// The four cells next to the exit portal where end crystals bring the dragon back
/// (`EnderDragonFight.tryRespawn`: three blocks from the centre, one above the portal level).
pub fn respawn_crystal_cells(level: i32) -> [[i32; 3]; 4] {
    [
        [3, level + 1, 0],
        [-3, level + 1, 0],
        [0, level + 1, 3],
        [0, level + 1, -3],
    ]
}

/// Centers of the four explosions vanilla spawns when the respawn sequence finishes
/// (`DragonRespawnAnimation.SUMMONING_DRAGON`, power 6, no block destruction).
pub fn respawn_crystal_explosions(cells: [[i32; 3]; 4]) -> [[f64; 3]; 4] {
    cells.map(|[x, y, z]| [f64::from(x) + 0.5, f64::from(y), f64::from(z) + 0.5])
}

/// Vanilla `DragonRespawnStage` timings: 100 ticks preparing, one spike every 40 ticks for ten
/// spikes, then 100 ticks summoning the dragon.
pub const RESPAWN_PREPARING_TICKS: u32 = 100;
pub const RESPAWN_PILLAR_INTERVAL: u32 = 40;
pub const RESPAWN_PILLAR_TICKS: u32 = 400;
pub const RESPAWN_SUMMONING_TICKS: u32 = 100;
/// The beam target used by `START` and `SUMMONING_DRAGON` (vanilla `BlockPos(0, 128, 0)`).
pub const RESPAWN_BEAM_TARGET: [i32; 3] = [0, 128, 0];
/// Vanilla `LevelEvent.ANIMATION_DRAGON_SUMMON_ROAR` in 26.3.
pub const DRAGON_SUMMON_ROAR_EVENT: i32 = 3001;
/// `EndCrystal` synched data: optional beam target and whether the bottom is drawn.
pub const END_CRYSTAL_BEAM_TARGET: u8 = 8;
pub const END_CRYSTAL_SHOW_BOTTOM: u8 = 9;

/// One action for the region to perform after a respawn stage tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RespawnAction {
    SetBeams(Option<[i32; 3]>),
    Roar,
    AimAtSpike { index: u8 },
    RestoreSpike { index: u8 },
    SpawnDragon,
}

/// Picks one crystal from each of the four required cells. `None` means the layout is invalid
/// and `tryRespawn` must not start.
pub fn require_respawn_crystals<T>(
    cells: [[i32; 3]; 4],
    mut crystal_at: impl FnMut([i32; 3]) -> Option<T>,
) -> Option<[T; 4]> {
    Some([
        crystal_at(cells[0])?,
        crystal_at(cells[1])?,
        crystal_at(cells[2])?,
        crystal_at(cells[3])?,
    ])
}

/// Sets an End crystal's beam target (and the placed-crystal `show_bottom = false`), mirroring
/// vanilla `EndCrystal.setBeamTarget` + `EndCrystalItem.useOn`.
pub fn set_crystal_beam(data: &mut EntityData, target: Option<[i32; 3]>) {
    if data.metadata.get(END_CRYSTAL_BEAM_TARGET).is_none() {
        data.metadata
            .define(END_CRYSTAL_BEAM_TARGET, MetaValue::OptionalBlockPos(None));
    }
    if data.metadata.get(END_CRYSTAL_SHOW_BOTTOM).is_none() {
        data.metadata
            .define(END_CRYSTAL_SHOW_BOTTOM, MetaValue::Boolean(true));
    }
    data.metadata
        .set(END_CRYSTAL_SHOW_BOTTOM, MetaValue::Boolean(false));
    data.metadata.set(
        END_CRYSTAL_BEAM_TARGET,
        MetaValue::OptionalBlockPos(
            target.map(|[x, y, z]| ferrite_protocol::types::BlockPos::new(x, y, z).pack()),
        ),
    );
}

/// Where the dragon egg appears once the dragon dies.
pub fn egg_position(origin: [i32; 3]) -> [i32; 3] {
    [origin[0], origin[1] + 4, origin[2]]
}

pub fn dragon_egg() -> Option<u16> {
    default_state(DRAGON_EGG)
}

/// How many chunks a gateway looks for land, each way from the ideal exit point.
const GATEWAY_WALK: i32 = 16;

/// Vanilla `findExitPortalXZPosTentative`: back up while there is land, then go forward to the
/// first land. Steps are chunks along the gateway's direction, 0 being the ideal exit.
fn gateway_exit_step(mut empty: impl FnMut(i32) -> bool) -> i32 {
    let mut step = 0;
    while step > -GATEWAY_WALK && !empty(step) {
        step -= 1;
    }
    for _ in 0..GATEWAY_WALK {
        if !empty(step) {
            break;
        }
        step += 1;
    }
    step
}

/// Where a gateway whose ideal exit is `exit` puts a player, building a small island when the
/// line has no land at all. `None` while the chunks are still loading; ask again next tick.
pub fn gateway_destination(
    source: &std::sync::Arc<super::anvil::AnvilChunkSource>,
    exit: [f64; 2],
    biome: i32,
) -> Option<[f64; 3]> {
    let length = exit[0].hypot(exit[1]);
    let point = |step: i32| {
        let scale = (length + 16.0 * f64::from(step)) / length;
        [
            (exit[0] * scale).floor() as i32,
            (exit[1] * scale).floor() as i32,
        ]
    };
    let chunk = |[x, z]: [i32; 2]| (x.div_euclid(16), z.div_euclid(16));
    let mut loaded = true;
    for step in -GATEWAY_WALK..=GATEWAY_WALK {
        let (x, z) = chunk(point(step));
        loaded &= source.prefetch(x, z, biome);
    }
    if !loaded {
        return None;
    }
    let step = gateway_exit_step(|step| {
        let (x, z) = chunk(point(step));
        source
            .with_loaded_chunk(x, z, |chunk| {
                chunk.sections().iter().all(|s| s.block_count() == 0)
            })
            .unwrap_or(true)
    });
    let target = point(step);
    let (chunk_x, chunk_z) = chunk(target);
    for dx in -1..=1 {
        for dz in -1..=1 {
            loaded &= source.prefetch(chunk_x + dx, chunk_z + dz, biome);
        }
    }
    if !loaded {
        return None;
    }
    // Vanilla `findValidSpawnInChunk`: the end stone with headroom nearest the world origin.
    let end_stone = default_state(END_STONE).map(u32::from)?;
    let mut spawn: Option<([i32; 2], i64)> = None;
    for x in chunk_x * 16..chunk_x * 16 + 16 {
        for z in chunk_z * 16..chunk_z * 16 + 16 {
            for y in 30..=128 {
                if source.block(x, y, z) != Some(end_stone)
                    || source.block(x, y + 1, z) != Some(0)
                    || source.block(x, y + 2, z) != Some(0)
                {
                    continue;
                }
                let distance = [x, y, z].into_iter().map(|v| i64::from(v).pow(2)).sum();
                if spawn.is_none_or(|(_, nearest)| distance < nearest) {
                    spawn = Some(([x, z], distance));
                }
            }
        }
    }
    if let Some((column, _)) = spawn
        && let Some(landing) = gateway_landing(column, |x, y, z| source.block(x, y, z))
    {
        return Some(landing);
    }
    let [x, z] = target;
    for (down, radius) in [(0_i32, 4_i32), (1, 3), (2, 1)] {
        for dx in -radius..=radius {
            for dz in -radius..=radius {
                if dx * dx + dz * dz <= radius * radius + 1
                    && source
                        .set_block(x + dx, 75 - down, z + dz, end_stone)
                        .is_err()
                {
                    return None;
                }
            }
        }
    }
    Some([f64::from(x) + 0.5, 76.0, f64::from(z) + 0.5])
}

/// How far around the ideal gateway exit to look for the outer island. Vanilla 26.3
/// `TheEndGatewayBlockEntity.findExitPosition` calls `findTallestBlock(level, pos.offset(0, 2, 0),
/// 5, false)` (checked with `javap` against the local server jar), so the radius is 5.
pub const GATEWAY_LANDING_RADIUS: i32 = 5;

/// Where a player stepping into a gateway lands: the nearest loaded column with ground and two
/// blocks of air above it, searched outward from the point 1024 blocks out. Vanilla searches
/// the nearest outer island; the ideal point can be over the void between islands. `None`
/// means no loaded column offered a safe landing.
pub fn gateway_landing(
    [center_x, center_z]: [i32; 2],
    mut block: impl FnMut(i32, i32, i32) -> Option<u32>,
) -> Option<[f64; 3]> {
    for radius in 0..=GATEWAY_LANDING_RADIUS {
        let mut best: Option<([i32; 3], i32)> = None;
        for dx in -radius..=radius {
            for dz in -radius..=radius {
                if radius > 0 && dx.abs() != radius && dz.abs() != radius {
                    continue;
                }
                let (x, z) = (center_x + dx, center_z + dz);
                let Some(top) = highest_solid(|y| block(x, y, z)) else {
                    continue;
                };
                if !(1..=253).contains(&top)
                    || block(x, top + 1, z) != Some(0)
                    || block(x, top + 2, z) != Some(0)
                {
                    continue;
                }
                let distance = dx * dx + dz * dz;
                if best.is_none_or(|(_, nearest)| distance < nearest) {
                    best = Some(([x, top, z], distance));
                }
            }
        }
        if let Some(([x, top, z], _)) = best {
            return Some([f64::from(x) + 0.5, f64::from(top) + 1.0, f64::from(z) + 0.5]);
        }
    }
    None
}

/// The position of gateway number `index` (0-based, wrapping at twenty): vanilla spaces them
/// evenly on a circle of radius 96 around the world origin at y 75.
pub fn gateway_position(index: u32) -> [i32; 3] {
    let angle = 2.0
        * (-std::f64::consts::PI + std::f64::consts::PI / 20.0 * f64::from(index % GATEWAY_COUNT));
    [
        (GATEWAY_RADIUS * angle.cos()).floor() as i32,
        GATEWAY_Y,
        (GATEWAY_RADIUS * angle.sin()).floor() as i32,
    ]
}

/// Vanilla `EndGatewayFeature`: the gateway block in a bedrock cross, with air around it.
pub fn gateway_blocks(origin: [i32; 3]) -> Vec<([i32; 3], u16)> {
    let (Some(bedrock), Some(gateway)) = (default_state(BEDROCK), default_state(END_GATEWAY))
    else {
        return Vec::new();
    };
    let mut blocks = Vec::new();
    for x in origin[0] - 1..=origin[0] + 1 {
        for y in origin[1] - 2..=origin[1] + 2 {
            for z in origin[2] - 1..=origin[2] + 1 {
                let same_x = x == origin[0];
                let same_y = y == origin[1];
                let same_z = z == origin[2];
                let not_center_y = (y - origin[1]).abs() == 2;
                let state = if same_x && same_y && same_z {
                    gateway
                } else if same_y {
                    0
                } else if (not_center_y && same_x && same_z)
                    || ((same_x || same_z) && !not_center_y)
                {
                    bedrock
                } else {
                    0
                };
                blocks.push(([x, y, z], state));
            }
        }
    }
    blocks
}

/// The block entity a gateway needs to draw its beam. Vanilla stores the age as a long and
/// renders the creation beam while `0 <= Age < 200`; `Age` 200 starts a gateway that was already
/// open on an older save without replaying the beam.
pub fn gateway_block_entity(age: i64) -> Option<ferrite_world::BlockEntity> {
    let type_id = ferrite_data::registries::id("minecraft:block_entity_type", END_GATEWAY)
        .and_then(|id| u32::try_from(id).ok())?;
    let mut data = ferrite_nbt::Compound::new();
    data.insert(
        "Age".into(),
        ferrite_nbt::Tag::Long(age.clamp(0, GATEWAY_SPAWN_TICKS)),
    );
    Some(ferrite_world::BlockEntity { type_id, data })
}

/// Advances a stored gateway's `Age` by one tick while it is below [`GATEWAY_SPAWN_TICKS`], so a
/// chunk packet built later (a new viewer, or the chunk after a reload) carries how far the
/// creation beam already got instead of the `Age = 0` it was created with. Vanilla ticks the
/// block entity on the server; the client advances its own copy, so nothing is sent. Returns
/// whether the stored age changed.
pub fn advance_gateway_age(source: &super::anvil::AnvilChunkSource, at: [i32; 3]) -> bool {
    source
        .update_block_entity(at[0], at[1], at[2], |slot| {
            let Some(entity) = slot.as_mut() else {
                return (false, false);
            };
            match entity.data.get("Age") {
                Some(ferrite_nbt::Tag::Long(age)) if *age < GATEWAY_SPAWN_TICKS => {
                    let next = *age + 1;
                    entity
                        .data
                        .insert("Age".into(), ferrite_nbt::Tag::Long(next));
                    (true, true)
                }
                _ => (false, false),
            }
        })
        .unwrap_or(false)
}

/// Ticks between the automatic purple beams of a gateway (`TheEndGatewayBlockEntity`: the beam
/// fires whenever `Age % 2400 == 0` and no beam is running).
pub const GATEWAY_BEAM_INTERVAL: i64 = 2400;
/// How long a purple beam lasts (`teleportCooldown`).
pub const GATEWAY_BEAM_TICKS: i32 = 40;
/// The block event id that starts the beam on the client (`blockEvent(pos, block, 1, 0)`).
pub const GATEWAY_BEAM_EVENT: u8 = 1;

/// The runtime clock of one gateway: its age and the cooldown of the purple beam.
///
/// The stored `Age` stops at [`GATEWAY_SPAWN_TICKS`] (rewriting it every tick would resave the
/// chunk forever), so this clock keeps counting in memory from that value. It restarts from the
/// stored age after a restart; vanilla saves the full age, so the 2400-tick phase can differ.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GatewayBeam {
    age: i64,
    cooldown: i32,
}

impl GatewayBeam {
    pub const fn new(age: i64) -> Self {
        Self { age, cooldown: 0 }
    }

    #[cfg(test)]
    pub const fn age(&self) -> i64 {
        self.age
    }

    pub const fn is_cooling_down(&self) -> bool {
        self.cooldown > 0
    }

    /// Vanilla `EndGatewayBlock.entityInside` refuses a teleport only while the purple beam's
    /// cooldown runs; the creation beam does not block it.
    pub const fn accepts_teleport(&self) -> bool {
        !self.is_cooling_down()
    }

    /// Vanilla `serverTick`: advances the age, runs the beam down, and starts a beam when the
    /// age reaches a multiple of 2400 while none is running. `true` on the tick the beam starts.
    pub fn tick(&mut self) -> bool {
        let cooling = self.is_cooling_down();
        self.age += 1;
        if cooling {
            self.cooldown -= 1;
            false
        } else if self.age % GATEWAY_BEAM_INTERVAL == 0 {
            self.cooldown = GATEWAY_BEAM_TICKS;
            true
        } else {
            false
        }
    }

    /// A teleport through the gateway starts the beam too (`triggerCooldown`). `false` when a
    /// beam is already running, so no second event is sent.
    pub fn trigger(&mut self) -> bool {
        if self.is_cooling_down() {
            return false;
        }
        self.cooldown = GATEWAY_BEAM_TICKS;
        true
    }
}

/// The `Age` stored in a gateway block entity, 0 when it has none.
pub fn gateway_stored_age(entity: &ferrite_world::BlockEntity) -> i64 {
    match entity.data.get("Age") {
        Some(ferrite_nbt::Tag::Long(age)) => *age,
        _ => 0,
    }
}

/// The registry id of the gateway block, for the beam's block event.
pub fn gateway_block_id() -> Option<i32> {
    ferrite_data::registries::id("minecraft:block", END_GATEWAY)
}

/// The tag sent in `ClientboundBlockEntityDataPacket`: the stored data without the chunk-local
/// coordinates the chunk save adds.
pub fn gateway_update_tag(entity: &ferrite_world::BlockEntity) -> ferrite_nbt::Compound {
    let mut data = entity.data.clone();
    data.shift_remove("x");
    data.shift_remove("y");
    data.shift_remove("z");
    data
}

/// Experience the dragon drops: 12000 for the first kill of a fight world, 500 afterwards.
pub fn dragon_experience(first_kill: bool) -> u32 {
    if first_kill { 12_000 } else { 500 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn layout(blocks: Vec<([i32; 3], u16)>) -> HashMap<[i32; 3], u16> {
        blocks.into_iter().collect()
    }

    fn named(state: u16) -> &'static str {
        ferrite_data::blocks::state(state).map_or("?", |(name, _)| name)
    }

    #[test]
    fn the_podium_is_a_bedrock_fountain_with_a_portal_in_its_middle() {
        let origin = [0, 64, 0];
        let active = layout(podium_blocks(origin, true));
        assert_eq!(
            named(active[&[0, 64, 0]]),
            BEDROCK,
            "the pillar stands in the middle"
        );
        assert_eq!(named(active[&[2, 64, 0]]), END_PORTAL);
        assert_eq!(named(active[&[1, 64, 1]]), END_PORTAL);
        assert_eq!(
            named(active[&[3, 64, 0]]),
            BEDROCK,
            "the rim of the top layer"
        );
        assert_eq!(named(active[&[0, 63, 0]]), BEDROCK, "under the portal");
        assert_eq!(
            named(active[&[3, 63, 0]]),
            END_STONE,
            "the outer ring below"
        );
        assert_eq!(active[&[3, 65, 0]], 0, "air above the rim");
        assert_eq!(named(active[&[0, 66, 0]]), BEDROCK, "the central column");
        assert_eq!(named(active[&[0, 67, 0]]), BEDROCK);
        assert_eq!(named(active[&[1, 66, 0]]), WALL_TORCH);
        let dormant = layout(podium_blocks(origin, false));
        assert_eq!(dormant[&[2, 64, 0]], 0, "no portal while the dragon lives");
        assert_eq!(named(dormant[&[3, 64, 0]]), BEDROCK);
    }

    #[test]
    fn twenty_gateways_sit_on_a_circle_of_ninety_six_blocks() {
        let all: Vec<[i32; 3]> = (0..GATEWAY_COUNT).map(gateway_position).collect();
        assert_eq!(all[0], [96, 75, 0], "the ring starts to the east");
        for position in &all {
            let r = f64::from(position[0]).hypot(f64::from(position[2]));
            assert!(
                (r - GATEWAY_RADIUS).abs() < 1.5,
                "{position:?} is {r} from the centre"
            );
            assert_eq!(position[1], GATEWAY_Y);
        }
        assert_eq!(gateway_position(GATEWAY_COUNT), all[0], "the ring wraps");
        let unique: std::collections::HashSet<_> = all.iter().collect();
        assert_eq!(unique.len(), 20);
    }

    #[test]
    fn a_gateway_is_a_bedrock_cross_around_the_portal_block() {
        let origin = [10, 75, 20];
        let blocks = layout(gateway_blocks(origin));
        assert_eq!(named(blocks[&origin]), END_GATEWAY);
        assert_eq!(named(blocks[&[10, 73, 20]]), BEDROCK, "below");
        assert_eq!(named(blocks[&[10, 77, 20]]), BEDROCK, "above");
        assert_eq!(
            named(blocks[&[10, 74, 20]]),
            BEDROCK,
            "the cross arm under the block"
        );
        assert_eq!(blocks[&[11, 75, 20]], 0, "air beside it");
        assert_eq!(blocks[&[11, 74, 21]], 0, "air in the corners");
        assert_eq!(blocks.len(), 3 * 5 * 3);
    }

    #[test]
    fn a_gateway_block_entity_carries_the_age_that_drives_its_beam() {
        let entity = gateway_block_entity(0).expect("the vanilla block entity registry");
        let expected = ferrite_data::registries::id("minecraft:block_entity_type", END_GATEWAY)
            .and_then(|id| u32::try_from(id).ok())
            .expect("the end gateway block entity type");
        assert_eq!(entity.type_id, expected);
        assert_eq!(entity.data.get("Age"), Some(&ferrite_nbt::Tag::Long(0)));
        let tag = gateway_update_tag(&entity);
        assert_eq!(tag.get("Age"), Some(&ferrite_nbt::Tag::Long(0)));
        assert!(tag.get("x").is_none());
        assert!(tag.get("y").is_none());
        assert!(tag.get("z").is_none());
        let finished = gateway_block_entity(GATEWAY_SPAWN_TICKS).unwrap();
        assert_eq!(
            finished.data.get("Age"),
            Some(&ferrite_nbt::Tag::Long(GATEWAY_SPAWN_TICKS))
        );
    }

    #[test]
    fn ten_spikes_ring_the_island_at_forty_two_blocks() {
        let columns: Vec<_> = (0..SPIKE_COUNT).map(spike_column).collect();
        // The columns of vanilla `EndSpikeFeature`.
        assert_eq!(
            columns,
            [
                [42, 0],
                [33, 24],
                [12, 39],
                [-13, 39],
                [-34, 24],
                [-42, -1],
                [-34, -25],
                [-13, -40],
                [12, -40],
                [33, -25],
            ]
        );
        assert_eq!(podium_floor(|y| Some(u32::from(y <= 60))), Some(60));
        assert_eq!(
            podium_floor(|_| None),
            None,
            "an unloaded chunk has no floor yet"
        );
    }

    #[test]
    fn a_caged_spike_top_is_the_bedrock_under_the_lid() {
        let state = |name| u32::from(ferrite_data::blocks::default_state(name).unwrap());
        let bedrock = state("minecraft:bedrock");
        let bars = state("minecraft:iron_bars");
        let caged = |y: i32| {
            Some(match y {
                82 => bars,
                79 => bedrock,
                ..79 => 1,
                _ => 0,
            })
        };
        assert_eq!(spike_top(caged), Some(79));
        assert_eq!(
            spike_top(|y| Some(if y == 76 { bedrock } else { 0 })),
            Some(76)
        );
        assert_eq!(spike_top(|_| None), None);
    }

    #[test]
    fn the_egg_sits_four_blocks_above_the_podium_floor() {
        assert_eq!(egg_position([0, 64, 0]), [0, 68, 0]);
        assert_eq!(named(dragon_egg().unwrap()), DRAGON_EGG);
        assert_eq!(dragon_experience(true), 12_000);
        assert_eq!(dragon_experience(false), 500);
    }

    #[test]
    fn only_the_first_kill_leaves_a_dragon_egg() {
        let first = layout(dragon_death_blocks([0, 64, 0], true));
        assert_eq!(named(first[&[2, 64, 0]]), END_PORTAL);
        assert_eq!(named(first[&[0, 68, 0]]), DRAGON_EGG);
        let later = layout(dragon_death_blocks([0, 64, 0], false));
        assert_eq!(named(later[&[2, 64, 0]]), END_PORTAL);
        assert_eq!(later.get(&[0, 68, 0]), None, "the egg is not duplicated");
    }

    #[test]
    fn a_void_column_has_no_top_but_the_podium_still_has_a_floor() {
        assert_eq!(highest_solid(|_| Some(0)), None);
        assert_eq!(podium_floor(|_| Some(0)), Some(63));
        assert_eq!(highest_solid(|y| Some(u32::from(y <= 70))), Some(70));
    }

    #[test]
    fn a_gateway_refuses_teleports_while_its_cooldown_runs() {
        let mut beam = GatewayBeam::new(GATEWAY_SPAWN_TICKS);
        assert!(beam.accepts_teleport(), "an open gateway takes a player");
        assert!(beam.trigger());
        assert!(
            !beam.accepts_teleport(),
            "the purple beam blocks the next trip"
        );
        for _ in 0..GATEWAY_BEAM_TICKS {
            beam.tick();
        }
        assert!(beam.accepts_teleport(), "the cooldown finished");
    }

    #[test]
    fn a_gateway_landing_finds_the_nearest_ground_and_skips_the_void() {
        let mut ground = HashMap::new();
        ground.insert((5, 0), 64);
        ground.insert((-4, 4), 80);
        // The nearer column is full to the build height, so there is no room to stand.
        ground.insert((2, 0), 255);
        let mut block = |x: i32, y: i32, z: i32| -> Option<u32> {
            match ground.get(&(x, z)) {
                Some(&top) if y == top => Some(1),
                Some(&top) if y > top => Some(0),
                _ => Some(0),
            }
        };
        assert_eq!(
            gateway_landing([0, 0], &mut block),
            Some([-3.5, 81.0, 4.5]),
            "the column without room and the farther one are skipped"
        );
        let mut void = |_: i32, _: i32, _: i32| Some(0);
        assert_eq!(gateway_landing([0, 0], &mut void), None);
    }

    #[test]
    fn the_gateway_landing_radius_is_vanillas_five() {
        assert_eq!(GATEWAY_LANDING_RADIUS, 5);
    }

    #[test]
    fn a_gateway_landing_at_1024_blocks_finds_solid_ground_within_five_blocks() {
        // Island ground 4 blocks from the ideal exit point, in the far island's chunk.
        let mut block = |x: i32, y: i32, z: i32| -> Option<u32> {
            Some(u32::from(x == 1020 && z == 0 && y <= 60))
        };
        assert_eq!(
            gateway_landing([1024, 0], &mut block),
            Some([1020.5, 61.0, 0.5]),
            "ground at the edge of the search radius is found and stood on"
        );
    }

    #[test]
    fn a_gateway_with_no_ground_within_five_blocks_cancels_instead_of_dropping_into_the_void() {
        // Ground exists 6 blocks away: beyond vanilla's radius, so the trip is cancelled.
        let mut block = |x: i32, y: i32, z: i32| -> Option<u32> {
            Some(u32::from(x == 1030 && z == 0 && y <= 60))
        };
        assert_eq!(gateway_landing([1024, 0], &mut block), None);
    }

    #[test]
    fn the_two_shortest_pillars_are_guarded() {
        let tops = [
            Some(100),
            Some(20),
            Some(30),
            Some(40),
            Some(50),
            Some(60),
            Some(70),
            Some(80),
            Some(90),
            Some(110),
        ];
        assert_eq!(guarded_spike_indices(&tops), vec![1, 2]);
        assert!(guarded_spike_indices(&tops[..9]).is_empty());
        let mut unloaded = tops;
        unloaded[4] = None;
        assert!(guarded_spike_indices(&unloaded).is_empty());
        // A host world with a missing podium falls back to the available columns instead of
        // leaving every spike uncaged.
        assert_eq!(guarded_spike_indices_lenient(&unloaded), vec![1, 2]);
    }

    #[test]
    fn a_guarded_spike_is_wrapped_in_seventy_three_iron_bars() {
        let bars = spike_cage_blocks([10, 60, 20]);
        assert_eq!(bars.len(), 73);
        let blocks = layout(bars.clone());
        assert_eq!(named(blocks[&[12, 60, 20]]), IRON_BARS, "ring bottom");
        assert_eq!(named(blocks[&[12, 62, 20]]), IRON_BARS, "ring side");
        assert_eq!(named(blocks[&[10, 63, 20]]), IRON_BARS, "lid");
        assert!(
            !blocks.contains_key(&[10, 61, 20]),
            "the crystal stays clear"
        );
        assert!(!blocks.contains_key(&[10, 60, 20]), "the spike stays clear");
        assert_eq!(
            bars.iter()
                .filter(|(_, state)| named(*state) == IRON_BARS)
                .count(),
            73
        );
    }

    #[test]
    fn summoning_explodes_the_four_crystals_at_their_centres() {
        let cells = respawn_crystal_cells(64);
        assert_eq!(
            respawn_crystal_explosions(cells),
            [
                [3.5, 65.0, 0.5],
                [-2.5, 65.0, 0.5],
                [0.5, 65.0, 3.5],
                [0.5, 65.0, -2.5],
            ]
        );
    }

    #[test]
    fn the_exit_portal_is_repaired_only_after_the_dragon_is_gone() {
        assert!(needs_exit_portal(true, false, None, false));
        assert!(!needs_exit_portal(true, false, None, true));
        assert!(!needs_exit_portal(false, false, None, false));
        assert!(!needs_exit_portal(true, true, None, false));
        assert!(!needs_exit_portal(
            true,
            false,
            Some(RespawnStage::SummoningPillars),
            false
        ));
    }
}

#[cfg(test)]
mod respawn_tests {
    use super::*;

    #[test]
    fn the_respawn_crystals_stand_on_the_bedrock_ring_of_the_podium() {
        let level = 60;
        let ring: std::collections::HashSet<[i32; 3]> = podium_blocks([0, level, 0], true)
            .into_iter()
            .filter(|(_, state)| Some(*state) == default_state(BEDROCK))
            .map(|(at, _)| at)
            .collect();
        for [x, y, z] in respawn_crystal_cells(level) {
            assert!(ring.contains(&[x, y - 1, z]), "bedrock under {x} {y} {z}");
        }
    }

    #[test]
    fn the_fight_survives_a_round_trip_through_nbt() {
        let mut fight = FightState {
            started: true,
            killed: true,
            gateways: 3,
            respawn_stage: Some(RespawnStage::SummoningPillars),
            respawn_ticks: 39,
            exit_portal_level: Some(64),
            ..Default::default()
        };
        fight.crystals.extend([0, 4, 9]);
        let back = Saved::from_nbt(&fight.saved().to_nbt()).unwrap();
        assert_eq!(back, fight.saved());
        let mut fresh = FightState::default();
        fresh.restore(back);
        assert!(fresh.started && fresh.killed && fresh.crystals.len() == 3);
        assert_eq!(fresh.respawn_stage, Some(RespawnStage::SummoningPillars));
        assert_eq!(fresh.respawn_ticks, 39);
        assert_eq!(fresh.exit_portal_level, Some(64));
    }

    #[test]
    fn the_respawn_layout_requires_all_four_cells() {
        let cells = respawn_crystal_cells(64);
        assert_eq!(require_respawn_crystals(cells, Some), Some(cells));
        for missing in 0..4 {
            assert_eq!(
                require_respawn_crystals(cells, |cell| (cell != cells[missing]).then_some(cell)),
                None,
                "missing cell {missing} must not start the sequence"
            );
        }
    }

    #[test]
    fn the_respawn_stage_matches_vanilla_delay_and_event_order() {
        let mut fight = FightState {
            started: true,
            killed: true,
            ..Default::default()
        };
        assert!(fight.begin_respawn(64));
        let mut events = Vec::new();
        for tick in 1..=700 {
            for action in fight.tick_respawn() {
                events.push((tick, action));
            }
            if fight.respawn_stage.is_none() {
                break;
            }
        }
        let roars: Vec<u32> = events
            .iter()
            .filter(|(_, action)| *action == RespawnAction::Roar)
            .map(|(tick, _)| *tick)
            .collect();
        assert_eq!(roars, vec![2, 52, 53, 54, 97, 505, 506, 507, 508, 584]);
        let aimed: Vec<u8> = events
            .iter()
            .filter_map(|(_, action)| match action {
                RespawnAction::AimAtSpike { index } => Some(*index),
                _ => None,
            })
            .collect();
        assert_eq!(aimed, (0..SPIKE_COUNT).collect::<Vec<_>>());
        let restored: Vec<u8> = events
            .iter()
            .filter_map(|(_, action)| match action {
                RespawnAction::RestoreSpike { index } => Some(*index),
                _ => None,
            })
            .collect();
        assert_eq!(restored, (0..SPIKE_COUNT).collect::<Vec<_>>());
        let spawns: Vec<u32> = events
            .iter()
            .filter_map(|(tick, action)| (*action == RespawnAction::SpawnDragon).then_some(*tick))
            .collect();
        assert_eq!(spawns, vec![604], "one dragon after the vanilla delay");
        assert_eq!(
            events
                .iter()
                .filter(|(_, action)| {
                    *action == RespawnAction::SetBeams(Some(RESPAWN_BEAM_TARGET))
                })
                .map(|(tick, _)| *tick)
                .collect::<Vec<_>>(),
            vec![1, 504]
        );
        assert!(fight.tick_respawn().is_empty());
        fight.finish_respawn();
        assert!(fight.dragon_alive);
        assert!(fight.tick_respawn().is_empty(), "the spawn is not repeated");
    }

    fn resumed(stage: RespawnStage, ticks: u32) -> FightState {
        let mut fight = FightState {
            started: true,
            killed: true,
            ..Default::default()
        };
        let mut saved = fight.saved();
        saved.respawn_stage = Some(stage);
        saved.respawn_ticks = ticks;
        fight.restore(saved);
        fight
    }

    #[test]
    fn a_restart_resumes_each_respawn_stage_at_its_saved_tick() {
        let mut start = resumed(RespawnStage::Start, 0);
        assert_eq!(
            start.tick_respawn(),
            vec![RespawnAction::SetBeams(Some(RESPAWN_BEAM_TARGET))]
        );
        assert_eq!(
            start.respawn_stage,
            Some(RespawnStage::PreparingToSummonPillars),
            "START resumes into preparing, not after it"
        );

        let mut preparing = resumed(RespawnStage::PreparingToSummonPillars, 49);
        assert!(preparing.tick_respawn().is_empty());
        assert_eq!(preparing.respawn_ticks, 50);
        assert_eq!(
            preparing.tick_respawn(),
            vec![RespawnAction::Roar],
            "the roar at tick 50 is not skipped after a restart"
        );

        let mut pillars = resumed(RespawnStage::SummoningPillars, 39);
        assert_eq!(
            pillars.tick_respawn(),
            vec![RespawnAction::RestoreSpike { index: 0 }],
            "the crystal for spike 0 is restored at tick 39"
        );
        assert_eq!(
            pillars.tick_respawn(),
            vec![RespawnAction::AimAtSpike { index: 1 }],
            "the next spike is aimed at tick 40"
        );

        let mut summoning = resumed(RespawnStage::SummoningDragon, 79);
        assert!(summoning.tick_respawn().is_empty());
        assert_eq!(summoning.respawn_ticks, 80);
        assert_eq!(summoning.tick_respawn(), vec![RespawnAction::Roar]);
        let mut near_spawn = resumed(RespawnStage::SummoningDragon, 99);
        assert!(near_spawn.tick_respawn().is_empty());
        assert_eq!(near_spawn.respawn_ticks, 100);
        assert_eq!(
            near_spawn.tick_respawn(),
            vec![RespawnAction::SpawnDragon],
            "the dragon spawns once the saved timer reaches 100"
        );
        let mut due = resumed(RespawnStage::SummoningDragon, 100);
        assert_eq!(
            due.tick_respawn(),
            vec![RespawnAction::SpawnDragon],
            "a save taken exactly at tick 100 spawns immediately"
        );
    }

    #[test]
    fn every_fight_field_survives_the_saved_file() {
        for stage in [
            None,
            Some(RespawnStage::Start),
            Some(RespawnStage::PreparingToSummonPillars),
            Some(RespawnStage::SummoningPillars),
            Some(RespawnStage::SummoningDragon),
        ] {
            let saved = Saved {
                started: true,
                killed: true,
                dragon_alive: stage.is_none(),
                gateways: 19,
                crystals: vec![0, 9],
                respawn_stage: stage,
                respawn_ticks: 399,
                exit_portal_level: Some(63),
            };
            assert_eq!(Saved::from_nbt(&saved.to_nbt()), Some(saved));
        }
    }

    #[test]
    fn an_interrupted_respawn_aborts_and_can_start_again() {
        let mut fight = FightState {
            started: true,
            killed: true,
            ..Default::default()
        };
        assert!(fight.begin_respawn(64));
        for _ in 0..50 {
            fight.tick_respawn();
        }
        assert_eq!(
            fight.respawn_stage,
            Some(RespawnStage::PreparingToSummonPillars)
        );
        fight.abort_respawn();
        assert_eq!(fight.respawn_stage, None);
        assert_eq!(fight.respawn_ticks, 0);
        assert!(fight.tick_respawn().is_empty());
        assert!(fight.begin_respawn(64), "the sequence can be retried");
        assert_eq!(fight.respawn_stage, Some(RespawnStage::Start));
    }

    #[test]
    fn a_saved_respawn_resumes_at_its_stage() {
        let mut fight = FightState {
            started: true,
            killed: true,
            gateways: 7,
            ..Default::default()
        };
        assert!(fight.begin_respawn(64));
        for _ in 0..102 {
            fight.tick_respawn();
        }
        assert_eq!(fight.respawn_stage, Some(RespawnStage::SummoningPillars));
        assert_eq!(fight.respawn_ticks, 0);
        let saved = fight.saved();
        let mut resumed = FightState::default();
        resumed.restore(saved.clone());
        assert_eq!(resumed.saved(), saved);
        assert_eq!(resumed.respawn_stage, Some(RespawnStage::SummoningPillars));
        assert_eq!(resumed.exit_portal_level, Some(64));
        assert_eq!(resumed.gateways, 7);
        assert!(resumed.killed && !resumed.dragon_alive);
        assert!(matches!(
            resumed.tick_respawn().as_slice(),
            [RespawnAction::AimAtSpike { index: 0 }]
        ));
    }

    #[test]
    fn respawn_crystals_show_a_beam_and_hide_their_bottom() {
        let mut crystal =
            ferrite_entity::dragon::new_crystal(ferrite_math::Vec3::new(0.5, 65.0, 0.5));
        set_crystal_beam(&mut crystal.data, Some([0, 128, 0]));
        assert_eq!(
            crystal.data.metadata.get(END_CRYSTAL_BEAM_TARGET),
            Some(&MetaValue::OptionalBlockPos(Some(
                ferrite_protocol::types::BlockPos::new(0, 128, 0).pack()
            )))
        );
        assert_eq!(
            crystal.data.metadata.get(END_CRYSTAL_SHOW_BOTTOM),
            Some(&MetaValue::Boolean(false))
        );
        set_crystal_beam(&mut crystal.data, None);
        assert_eq!(
            crystal.data.metadata.get(END_CRYSTAL_BEAM_TARGET),
            Some(&MetaValue::OptionalBlockPos(None))
        );
    }

    #[test]
    fn fight_opens_each_gateway_once_and_stops_after_the_ring() {
        let mut fight = FightState {
            gateways: GATEWAY_COUNT - 1,
            ..Default::default()
        };
        let last = fight.open_next_gateway();
        assert_eq!(last, Some(gateway_position(GATEWAY_COUNT - 1)));
        assert_eq!(fight.gateways, GATEWAY_COUNT);
        assert_eq!(fight.open_next_gateway(), None);
        assert_eq!(fight.gateways, GATEWAY_COUNT);

        let oversized = Saved {
            started: true,
            killed: true,
            dragon_alive: false,
            gateways: u32::MAX,
            crystals: Vec::new(),
            respawn_stage: None,
            respawn_ticks: 0,
            exit_portal_level: None,
        };
        let restored = Saved::from_nbt(&oversized.to_nbt()).unwrap();
        assert_eq!(restored.gateways, GATEWAY_COUNT);
    }

    #[test]
    fn the_beam_starts_on_the_2400th_tick_and_lasts_forty_ticks() {
        let mut beam = GatewayBeam::new(GATEWAY_SPAWN_TICKS);
        let mut starts = Vec::new();
        let mut cooling = Vec::new();
        while beam.age() < 2 * GATEWAY_BEAM_INTERVAL + 100 {
            let fired = beam.tick();
            if fired {
                starts.push(beam.age());
            }
            if beam.is_cooling_down() {
                cooling.push(beam.age());
            }
        }
        assert_eq!(starts, vec![2400, 4800], "one beam per 2400 ticks of age");
        // After the start at age 2400 the cooldown reads 40 and runs out 40 ticks later.
        assert_eq!(
            cooling.iter().filter(|a| (2400..2440).contains(*a)).count(),
            40
        );
        assert!(!cooling.contains(&2440), "the beam is over after 40 ticks");
    }

    #[test]
    fn nothing_fires_during_the_creation_beam_or_between_intervals() {
        let mut beam = GatewayBeam::new(0);
        for _ in 0..2399 {
            assert!(!beam.tick());
            assert!(!beam.is_cooling_down());
        }
        assert_eq!(beam.age(), 2399);
        assert!(beam.tick(), "age 2400");
        assert!(beam.is_cooling_down());
    }

    #[test]
    fn a_teleport_starts_the_beam_once_and_a_running_beam_ignores_it() {
        let mut beam = GatewayBeam::new(GATEWAY_SPAWN_TICKS);
        assert!(beam.trigger());
        assert!(beam.is_cooling_down());
        assert!(!beam.trigger(), "no second event while the beam runs");
        for _ in 0..GATEWAY_BEAM_TICKS - 1 {
            assert!(!beam.tick());
        }
        assert!(beam.is_cooling_down(), "39 ticks in");
        beam.tick();
        assert!(!beam.is_cooling_down(), "over after 40");
        assert!(beam.trigger(), "a new teleport can start another");
    }

    #[test]
    fn an_automatic_beam_is_not_restarted_while_a_teleport_beam_runs() {
        // A teleport beam running across the 2400 mark swallows the automatic one, as vanilla.
        let mut beam = GatewayBeam::new(2390);
        assert!(beam.trigger());
        for _ in 0..20 {
            assert!(!beam.tick());
        }
        assert_eq!(beam.age(), 2410);
    }

    #[test]
    fn the_stored_age_and_block_id_come_from_the_block_entity() {
        let entity = gateway_block_entity(50).unwrap();
        assert_eq!(gateway_stored_age(&entity), 50);
        assert_eq!(
            gateway_stored_age(&ferrite_world::BlockEntity {
                type_id: entity.type_id,
                data: ferrite_nbt::Compound::new(),
            }),
            0
        );
        assert_eq!(
            gateway_block_id(),
            ferrite_data::registries::id("minecraft:block", "minecraft:end_gateway")
        );
    }

    #[test]
    fn a_gateway_walks_to_land() {
        // Void at the ideal exit: go outward to the first land.
        assert_eq!(gateway_exit_step(|step| step < 3), 3);
        // Land at the ideal exit: stop at the near edge of that stretch.
        assert_eq!(gateway_exit_step(|step| step < -2), -2);
        assert_eq!(gateway_exit_step(|_| true), GATEWAY_WALK);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_gateway_over_open_void_builds_an_island() {
        let source = super::super::anvil::AnvilChunkSource::new_memory_dimension(
            None,
            super::super::Dimension::End,
        );
        let landing = tokio::time::timeout(std::time::Duration::from_secs(30), async {
            loop {
                if let Some(landing) = gateway_destination(&source, [1024.0, 0.0], 0) {
                    break landing;
                }
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("the destination");
        let [x, y, z] = landing.map(|v| v.floor() as i32);
        assert_ne!(source.block(x, y - 1, z), Some(0), "something to stand on");
        assert_eq!(source.block(x, y, z), Some(0));
    }
}
