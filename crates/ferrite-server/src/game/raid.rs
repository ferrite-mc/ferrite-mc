//! Village raids: a player with Bad Omen near a villager starts a raid, waves of raiders spawn
//! around the village, and clearing the last wave makes every surviving raider celebrate
//! (`Raider.IS_CELEBRATING`, which includes `Witch.CELEBRATING`) and grants nearby players Hero
//! of the Village.
//!
//! The deterministic wave rules live in [`ferrite_entity::raid`]. A raid is owned by the region
//! that holds its village; `split`/`merge` move it with that region. Raider deaths are ordinary
//! mob deaths, so the existing AI, loot and metadata paths apply.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use ferrite_entity::effect::{Effect, MobEffectInstance};
use ferrite_entity::mob::{self, MobKind};
use ferrite_entity::{BlockGetter, EntityKey, EntityStore, Flags, Rng};
use ferrite_math::Vec3;
use ferrite_nbt::{Compound, List, Tag, binary};
use uuid::Uuid;

use super::Dimension;
use super::region::Player;

use ferrite_entity::raid as rules;
pub use ferrite_entity::raid::{
    BAD_OMEN_DURATION, CELEBRATION_TICKS, HERO_DURATION, RAID_TIMEOUT_TICKS, VILLAGE_RANGE,
    WAVE_BREAK_TICKS,
};

/// Where a raid is in its lifecycle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RaidStatus {
    Ongoing,
    /// The last wave died: raiders celebrate and nearby players get Hero of the Village.
    Victory,
    /// The raid timed out; its remaining raiders are left to the ordinary mob rules.
    Lost,
    /// The celebration finished and the raid has been removed.
    Finished,
}

/// One live raid.
#[derive(Debug, Clone)]
pub struct Raid {
    pub center: [i32; 3],
    pub dimension: Dimension,
    /// Zero-based wave the raid is fighting.
    pub wave: u32,
    /// Waves this raid was started with (`Bad Omen` level + 3).
    pub total_waves: u32,
    pub status: RaidStatus,
    /// Ticks since the current wave was spawned or since the victory started.
    pub ticks: u32,
    /// Ticks left before the next wave may spawn; `None` while a wave is still alive.
    pub next_wave: Option<u32>,
    /// Every raider this raid spawned, across all waves.
    pub spawned: Vec<Uuid>,
}

impl Raid {
    fn new(center: [i32; 3], dimension: Dimension, amplifier: i32, difficulty: i32) -> Self {
        Self {
            center,
            dimension,
            wave: 0,
            total_waves: rules::wave_count_for_difficulty(difficulty.clamp(1, 3), amplifier),
            status: RaidStatus::Ongoing,
            ticks: 0,
            next_wave: None,
            spawned: Vec::new(),
        }
    }

    /// Serializes a raid into the world data file. UUIDs are stored as four ints, the same
    /// shape vanilla uses for `UUID` fields.
    fn to_nbt(&self) -> Compound {
        let mut data = Compound::new();
        data.insert("Center".into(), Tag::IntArray(self.center.to_vec()));
        data.insert("Dimension".into(), Tag::String(self.dimension.key().into()));
        data.insert("Wave".into(), Tag::Int(self.wave as i32));
        data.insert("TotalWaves".into(), Tag::Int(self.total_waves as i32));
        data.insert("Status".into(), Tag::String(self.status.name().into()));
        data.insert("Ticks".into(), Tag::Int(self.ticks as i32));
        data.insert(
            "NextWave".into(),
            self.next_wave
                .map_or(Tag::Int(-1), |ticks| Tag::Int(ticks as i32)),
        );
        data.insert(
            "Spawned".into(),
            Tag::List(List::IntArray(
                self.spawned.iter().map(|uuid| uuid_words(*uuid)).collect(),
            )),
        );
        data
    }

    fn from_nbt(data: &Compound) -> Option<Self> {
        let center = match data.get("Center")? {
            Tag::IntArray(values) if values.len() == 3 => [values[0], values[1], values[2]],
            _ => return None,
        };
        let dimension = match data.get("Dimension")? {
            Tag::String(key) => Dimension::from_key(key)?,
            _ => return None,
        };
        let status = match data.get("Status")? {
            Tag::String(name) => RaidStatus::from_name(name)?,
            _ => return None,
        };
        let mut spawned = Vec::new();
        if let Some(Tag::List(List::IntArray(words))) = data.get("Spawned") {
            spawned.extend(words.iter().filter_map(|words| uuid_from_words(words)));
        }
        let next_wave = match data.get("NextWave") {
            Some(Tag::Int(ticks)) if *ticks >= 0 => Some(*ticks as u32),
            _ => None,
        };
        Some(Self {
            center,
            dimension,
            wave: int(data, "Wave").unwrap_or(0).max(0) as u32,
            total_waves: int(data, "TotalWaves").unwrap_or(3).max(1) as u32,
            status,
            ticks: int(data, "Ticks").unwrap_or(0).max(0) as u32,
            next_wave,
            spawned,
        })
    }
}

impl RaidStatus {
    fn name(self) -> &'static str {
        match self {
            Self::Ongoing => "ongoing",
            Self::Victory => "victory",
            Self::Lost => "lost",
            Self::Finished => "finished",
        }
    }

    fn from_name(name: &str) -> Option<Self> {
        match name {
            "ongoing" => Some(Self::Ongoing),
            "victory" => Some(Self::Victory),
            "lost" => Some(Self::Lost),
            "finished" => Some(Self::Finished),
            _ => None,
        }
    }
}

fn int(data: &Compound, key: &str) -> Option<i32> {
    match data.get(key) {
        Some(Tag::Int(value)) => Some(*value),
        _ => None,
    }
}

fn uuid_words(uuid: Uuid) -> Vec<i32> {
    let n = uuid.as_u128();
    vec![
        (n >> 96) as u32 as i32,
        (n >> 64) as u32 as i32,
        (n >> 32) as u32 as i32,
        n as u32 as i32,
    ]
}

fn uuid_from_words(words: &[i32]) -> Option<Uuid> {
    if words.len() != 4 {
        return None;
    }
    let mut n: u128 = 0;
    for word in words {
        n = (n << 32) | u128::from(*word as u32);
    }
    Some(Uuid::from_u128(n))
}

/// All raids a region holds.
#[derive(Debug, Default)]
pub struct RaidManager {
    raids: Vec<Raid>,
}

impl RaidManager {
    /// Adds a raid loaded from disk or received from another region.
    pub fn add(&mut self, raid: Raid) {
        self.raids.push(raid);
    }

    /// Takes every raid out of this region, for shutdown persistence.
    pub fn take_all(&mut self) -> Vec<Raid> {
        std::mem::take(&mut self.raids)
    }

    /// True when the point lies inside an existing raid's village.
    pub fn near(&self, pos: [i32; 3], dimension: Dimension) -> bool {
        self.raids.iter().any(|raid| {
            raid.dimension == dimension && horizontal_distance(raid.center, pos) < VILLAGE_RANGE
        })
    }

    /// One region tick: starts raids for Bad Omen players and advances or finishes the live
    /// raids of this dimension.
    #[allow(clippy::too_many_arguments)]
    pub fn tick(
        &mut self,
        store: &mut EntityStore,
        players: &mut HashMap<Uuid, Player>,
        rng: &mut Rng,
        blocks: &impl BlockGetter,
        dimension: Dimension,
        raids_enabled: bool,
        difficulty: i32,
    ) {
        // The common case (no raid and nobody carrying Bad Omen) skips the village scan
        // entirely; this runs every region tick.
        if self.raids.is_empty()
            && !players
                .values()
                .any(|p| p.effects.has(Effect::BadOmen) || p.effects.has(Effect::RaidOmen))
        {
            return;
        }
        // The `raids` rule stops new Bad Omen raids; a raid already in progress keeps ticking.
        if raids_enabled {
            self.start_ready(store, players, rng, blocks, dimension, difficulty);
        }
        for raid in &mut self.raids {
            if raid.dimension != dimension {
                continue;
            }
            match raid.status {
                RaidStatus::Ongoing => {
                    raid.ticks = raid.ticks.saturating_add(1);
                    if raid.ticks >= RAID_TIMEOUT_TICKS {
                        raid.status = RaidStatus::Lost;
                        continue;
                    }
                    if raiders_alive(store, &raid.spawned) {
                        continue;
                    }
                    match raid.next_wave {
                        Some(wait) if wait > 1 => raid.next_wave = Some(wait - 1),
                        Some(_) => {
                            raid.wave += 1;
                            raid.next_wave = None;
                            spawn_wave(raid, store, rng, blocks, difficulty);
                        }
                        None if raid.wave + 1 >= raid.total_waves => {
                            begin_victory(raid, store, players);
                        }
                        None => raid.next_wave = Some(WAVE_BREAK_TICKS),
                    }
                }
                RaidStatus::Victory => {
                    raid.ticks = raid.ticks.saturating_add(1);
                    if raid.ticks >= CELEBRATION_TICKS {
                        stop_celebration(raid, store);
                        raid.status = RaidStatus::Finished;
                    }
                }
                RaidStatus::Lost | RaidStatus::Finished => {}
            }
        }
        self.raids
            .retain(|raid| !matches!(raid.status, RaidStatus::Finished | RaidStatus::Lost));
    }

    fn start_ready(
        &mut self,
        store: &mut EntityStore,
        players: &mut HashMap<Uuid, Player>,
        rng: &mut Rng,
        blocks: &impl BlockGetter,
        dimension: Dimension,
        difficulty: i32,
    ) {
        if dimension != Dimension::Overworld {
            return;
        }
        let mut starts = Vec::new();
        for player in players.values_mut() {
            // Raid Omen is the forced alternative to Bad Omen: it starts the same sized raid at
            // the nearest village and is consumed, without requiring a raid captain kill.
            let omen = if player.effects.has(Effect::RaidOmen) {
                Some(Effect::RaidOmen)
            } else if player.effects.has(Effect::BadOmen) {
                Some(Effect::BadOmen)
            } else {
                None
            };
            let Some(omen) = omen else {
                continue;
            };
            let amplifier = player
                .effects
                .get(omen)
                .map_or(0, |instance| instance.amplifier);
            let Some(center) = village_center(blocks, player.pos) else {
                continue;
            };
            if self.near(center, dimension) {
                continue;
            }
            // Vanilla consumes the effect when the raid starts (`Raids.startRaid`).
            player.remove_effect(omen);
            starts.push((center, amplifier));
        }
        for (center, amplifier) in starts {
            let mut raid = Raid::new(center, dimension, amplifier, difficulty);
            spawn_wave(&mut raid, store, rng, blocks, difficulty);
            self.raids.push(raid);
        }
    }

    /// Moves the raids whose village belongs to a split-off region.
    pub fn split(&mut self, take: impl Fn([i32; 3]) -> bool) -> Self {
        let (moving, staying) = std::mem::take(&mut self.raids)
            .into_iter()
            .partition(|raid: &Raid| take(raid.center));
        self.raids = staying;
        Self { raids: moving }
    }

    /// Absorbs the raids of a merged region.
    pub fn merge(&mut self, mut other: Self) {
        self.raids.append(&mut other.raids);
    }
}

/// File below a dimension's storage root that holds the live raids.
const RAID_FILE: &str = "data/minecraft/raids.dat";

fn raids_path(root: &Path) -> PathBuf {
    root.join(RAID_FILE)
}

/// Writes every live raid of one dimension, atomically. An empty list removes the file so a
/// finished raid cannot come back after a restart.
pub fn save_raids(root: &Path, raids: &[Raid]) -> std::io::Result<()> {
    let path = raids_path(root);
    if raids.is_empty() {
        return match std::fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error),
        };
    }
    let mut data = Compound::new();
    data.insert(
        "Raids".into(),
        Tag::List(List::Compound(raids.iter().map(Raid::to_nbt).collect())),
    );
    let mut root_tag = Compound::new();
    root_tag.insert("data".into(), Tag::Compound(data));
    root_tag.insert("DataVersion".into(), Tag::Int(5023));
    let bytes =
        binary::write_compressed("raids", &Tag::Compound(root_tag), binary::Compression::Gzip)
            .map_err(std::io::Error::other)?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let temp = path.with_extension("dat.tmp");
    std::fs::write(&temp, bytes)?;
    std::fs::rename(temp, path)
}

/// Reads the live raids of one dimension. A missing or corrupt file means no raids.
pub fn load_raids(root: &Path) -> Vec<Raid> {
    let path = raids_path(root);
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Vec::new(),
        Err(error) => {
            tracing::warn!(path = %path.display(), %error, "ignoring an unreadable raid save");
            return Vec::new();
        }
    };
    let Ok((_, Tag::Compound(root_tag))) =
        binary::read_compressed(&bytes, binary::Compression::Gzip)
    else {
        tracing::warn!(path = %path.display(), "ignoring a corrupt raid save");
        return Vec::new();
    };
    let Some(Tag::Compound(data)) = root_tag.get("data") else {
        return Vec::new();
    };
    let Some(Tag::List(List::Compound(entries))) = data.get("Raids") else {
        return Vec::new();
    };
    entries.iter().filter_map(Raid::from_nbt).collect()
}

fn horizontal_distance(a: [i32; 3], b: [i32; 3]) -> f64 {
    let dx = f64::from(a[0] - b[0]);
    let dz = f64::from(a[2] - b[2]);
    dx.hypot(dz)
}

/// Whether a block state is a `minecraft:village` point of interest: a bed's head (home), a
/// bell (meeting) or a profession's workstation.
fn is_village_poi(name: &str, props: &[(&str, &str)]) -> bool {
    if name.ends_with("_bed") {
        return props.contains(&("part", "head"));
    }
    matches!(
        name,
        "minecraft:bell"
            | "minecraft:blast_furnace"
            | "minecraft:smoker"
            | "minecraft:cartography_table"
            | "minecraft:brewing_stand"
            | "minecraft:composter"
            | "minecraft:barrel"
            | "minecraft:fletching_table"
            | "minecraft:cauldron"
            | "minecraft:water_cauldron"
            | "minecraft:lava_cauldron"
            | "minecraft:powder_snow_cauldron"
            | "minecraft:lectern"
            | "minecraft:stonecutter"
            | "minecraft:loom"
            | "minecraft:smithing_table"
            | "minecraft:grindstone"
    )
}

/// Which block state ids are village points of interest.
fn village_poi_states() -> &'static [bool] {
    static TABLE: std::sync::OnceLock<Vec<bool>> = std::sync::OnceLock::new();
    TABLE.get_or_init(|| {
        (0..=u16::MAX)
            .map_while(ferrite_data::blocks::state)
            .map(|(name, props)| is_village_poi(name, props))
            .collect()
    })
}

/// `PoiManager.getInRange`: every village point of interest within `radius` blocks (a sphere) of
/// `at`, found by reading the loaded blocks.
fn village_pois(blocks: &impl BlockGetter, at: [i32; 3], radius: i32) -> Vec<[i32; 3]> {
    let table = village_poi_states();
    let limit = i64::from(radius) * i64::from(radius);
    let mut found = Vec::new();
    for x in at[0] - radius..=at[0] + radius {
        for z in at[2] - radius..=at[2] + radius {
            let flat = i64::from(x - at[0]).pow(2) + i64::from(z - at[2]).pow(2);
            if flat > limit {
                continue;
            }
            for y in (at[1] - radius).max(-64)..=(at[1] + radius).min(320) {
                if flat + i64::from(y - at[1]).pow(2) > limit {
                    continue;
                }
                if let Some(id) = blocks.block_state(x, y, z)
                    && table.get(usize::from(id)).copied().unwrap_or(false)
                {
                    found.push([x, y, z]);
                }
            }
        }
    }
    found
}

/// `Raids.createOrExtendRaid`'s centre: the average position of the village points of interest
/// within 64 blocks of the player; `None` when there is no village, where vanilla stops the raid.
fn village_center(blocks: &impl BlockGetter, at: [f64; 3]) -> Option<[i32; 3]> {
    let here = [
        at[0].floor() as i32,
        at[1].floor() as i32,
        at[2].floor() as i32,
    ];
    let pois = village_pois(blocks, here, 64);
    if pois.is_empty() {
        return None;
    }
    let n = pois.len() as f64;
    let sum = pois.iter().fold([0.0f64; 3], |acc, p| {
        [
            acc[0] + f64::from(p[0]),
            acc[1] + f64::from(p[1]),
            acc[2] + f64::from(p[2]),
        ]
    });
    Some([
        (sum[0] / n).floor() as i32,
        (sum[1] / n).floor() as i32,
        (sum[2] / n).floor() as i32,
    ])
}

/// `ServerLevel.isVillage`: a village point of interest in a section within two sections of
/// `pos`'s.
fn is_village(pois: &[[i32; 3]], pos: [i32; 3]) -> bool {
    pois.iter()
        .any(|p| (0..3).all(|axis| ((p[axis] >> 4) - (pos[axis] >> 4)).abs() <= 2))
}

/// `Raid.findRandomSpawnPos`: 20 points on a ring around the village centre whose radius is
/// `32 * (0.22 * (cooldown / 20) - 0.24)` blocks, i.e. about 98 when a wave starts with its
/// 300-tick cooldown. The angle starts at one random value and steps by `π / 8`; each point
/// gets `floor(nextInt(3) * multiplier)` blocks of jitter. A point is rejected when its surface
/// is more than 96 blocks above or below the centre, when it is inside the village among the
/// first eight attempts, or when it is not standable. The chunk-loaded and entity-ticking
/// checks are left to the caller's loaded world.
fn find_spawn_pos(
    raid: &Raid,
    pois: &[[i32; 3]],
    rng: &mut Rng,
    blocks: &impl BlockGetter,
) -> Option<[i32; 3]> {
    let multiplier = rules::spawn_radius_multiplier(rules::WAVE_SPAWN_COOLDOWN);
    let radius = rules::SPAWN_RADIUS * multiplier;
    let start_angle = f64::from(rng.next_f32()) * std::f64::consts::TAU;
    for attempt in 0..rules::SPAWN_ATTEMPTS {
        let angle = start_angle + rules::SPAWN_ANGLE_STEP * f64::from(attempt);
        let x = raid.center[0]
            + (angle.cos() * radius).floor() as i32
            + (f64::from(rng.next_int(3)) * multiplier).floor() as i32;
        let z = raid.center[2]
            + (angle.sin() * radius).floor() as i32
            + (f64::from(rng.next_int(3)) * multiplier).floor() as i32;
        let Some(y) = top_block_y(blocks, x, z) else {
            continue;
        };
        if (y - raid.center[1]).abs() > 96 {
            continue;
        }
        // The first eight attempts cannot be inside the village.
        if attempt > 7 && is_village(pois, [x, y, z]) {
            continue;
        }
        if standable(blocks, x, y, z) {
            return Some([x, y, z]);
        }
    }
    None
}

/// `Heightmap.WORLD_SURFACE`: the y of the first block above the top non-air block (fluids
/// count as surface).
fn top_block_y(blocks: &impl BlockGetter, x: i32, z: i32) -> Option<i32> {
    (-64..=319).rev().find_map(|y| {
        let (name, _) = blocks
            .block_state(x, y, z)
            .and_then(ferrite_data::blocks::state)?;
        (!name.ends_with("air")).then_some(y + 1)
    })
}

/// `SpawnPlacements.isSpawnPositionOk`: solid ground below, free body space, no fluid.
fn standable(blocks: &impl BlockGetter, x: i32, y: i32, z: i32) -> bool {
    let solid = |y| {
        blocks
            .block_state(x, y, z)
            .is_some_and(ferrite_entity::spawn::is_solid)
    };
    let clear = |y| {
        blocks
            .block_state(x, y, z)
            .and_then(ferrite_data::blocks::state)
            .is_some_and(|(name, _)| name.ends_with("air"))
    };
    solid(y - 1) && clear(y) && clear(y + 1)
}

fn spawn_wave(
    raid: &mut Raid,
    store: &mut EntityStore,
    rng: &mut Rng,
    blocks: &impl BlockGetter,
    difficulty: i32,
) {
    let difficulty = difficulty.clamp(1, 3);
    let base_groups = rules::wave_count_for_difficulty(difficulty, 0);
    let is_bonus = raid.wave >= base_groups;
    let raiders = rules::wave_composition(raid.wave, difficulty, is_bonus, rng);
    // Vanilla spawns the whole group at one position; a centre fallback keeps the wave alive when
    // no standable point exists.
    let pois = village_pois(blocks, raid.center, 64);
    let [px, py, pz] = find_spawn_pos(raid, &pois, rng, blocks).unwrap_or_else(|| {
        let [x, y, z] = raid.center;
        [x, surface_y(blocks, x, z, y) as i32, z]
    });
    let (x, y, z) = (f64::from(px) + 0.5, f64::from(py), f64::from(pz) + 0.5);
    let wave_number = raid.wave + 1;
    let mut leader_set = false;
    let mut ravagers = 0u32;
    for kind in raiders {
        let mut record = mob::new_mob(kind, Vec3::new(x, y, z), rng);
        if let Some(state) = record.data.mob.as_mut() {
            // `Raid.spawnGroup`: the first raider able to lead becomes the wave's captain, wears
            // the ominous banner and drops it for certain (`Raid.setLeader`).
            let leads = !leader_set && kind != MobKind::Ravager && kind != MobKind::Witch;
            leader_set |= leads;
            state.raid_captain = leads;
            state.raid_home = Some(raid.center);
        }
        if record.data.mob.as_ref().is_some_and(|s| s.raid_captain)
            && let Some(banner) = ferrite_entity::raid::ominous_banner()
        {
            record
                .data
                .equipment
                .set(ferrite_entity::EquipmentSlot::Head, Some(banner));
            record.data.equipment.set_drop_chance(
                ferrite_entity::EquipmentSlot::Head,
                ferrite_entity::equipment::GUARANTEED_DROP_CHANCE,
            );
        }
        let weapon = match kind {
            MobKind::Pillager => Some("minecraft:crossbow"),
            MobKind::Vindicator => Some("minecraft:iron_axe"),
            _ => None,
        };
        if let Some(weapon) = weapon
            && let Some(stack) = ferrite_item::ItemStack::from_name(weapon)
        {
            record
                .data
                .equipment
                .set(ferrite_entity::EquipmentSlot::MainHand, Some(stack));
        }
        mob::sync_state_metadata(&mut record.data);
        raid.spawned.push(record.data.uuid);
        let vehicle = record.data.uuid;
        store.insert(record);
        if kind == MobKind::Ravager {
            if let Some(rider_kind) = ferrite_entity::raid::ravager_rider(wave_number, ravagers) {
                spawn_rider(raid, store, rng, rider_kind, vehicle, Vec3::new(x, y, z));
            }
            ravagers += 1;
        }
    }
}

/// A raider that rides a ravager (`Raid.spawnGroup`): it joins the raid like the rest of the wave
/// and shares the ravager's position.
fn spawn_rider(
    raid: &mut Raid,
    store: &mut EntityStore,
    rng: &mut Rng,
    kind: MobKind,
    vehicle: Uuid,
    at: Vec3,
) {
    let mut record = mob::new_mob(kind, at, rng);
    if let Some(state) = record.data.mob.as_mut() {
        state.raid_home = Some(raid.center);
    }
    let weapon = match kind {
        MobKind::Pillager => Some("minecraft:crossbow"),
        MobKind::Vindicator => Some("minecraft:iron_axe"),
        _ => None,
    };
    if let Some(weapon) = weapon
        && let Some(stack) = ferrite_item::ItemStack::from_name(weapon)
    {
        record
            .data
            .equipment
            .set(ferrite_entity::EquipmentSlot::MainHand, Some(stack));
    }
    mob::sync_state_metadata(&mut record.data);
    let rider = record.data.uuid;
    raid.spawned.push(rider);
    store.insert(record);
    if super::ride::mount_in(rider, vehicle, false, Some(MobKind::Ravager.name())).is_ok()
        && let Some(key) = entity_key(store, vehicle)
        && let Some(state) = mob::state_mut(store, key)
    {
        state.has_rider = true;
    }
}

/// The highest block surface near `around` (within 24 above and 32 below).
fn surface_y(blocks: &impl BlockGetter, x: i32, z: i32, around: i32) -> f64 {
    for y in (around - 32..=around + 24).rev() {
        let Some((name, _)) = blocks
            .block_state(x, y, z)
            .and_then(ferrite_data::blocks::state)
        else {
            continue;
        };
        let air = name == "minecraft:air"
            || name == "minecraft:cave_air"
            || name == "minecraft:void_air"
            || name.ends_with("_air");
        let fluid = name.ends_with("water") || name.ends_with("lava");
        if !air && !fluid {
            return f64::from(y + 1);
        }
    }
    f64::from(around)
}

fn raiders_alive(store: &EntityStore, spawned: &[Uuid]) -> bool {
    store.keys().iter().any(|&key| {
        let Some(data) = store.data(key) else {
            return false;
        };
        if !spawned.contains(&data.uuid)
            || store
                .flags(key)
                .is_some_and(|flags| flags.has(Flags::REMOVED))
        {
            return false;
        }
        data.mob.is_some_and(|state| !state.is_dead())
    })
}

fn entity_key(store: &EntityStore, uuid: Uuid) -> Option<EntityKey> {
    store
        .keys()
        .iter()
        .copied()
        .find(|&key| store.data(key).is_some_and(|data| data.uuid == uuid))
}

fn begin_victory(raid: &mut Raid, store: &mut EntityStore, players: &mut HashMap<Uuid, Player>) {
    raid.status = RaidStatus::Victory;
    raid.ticks = 0;
    for &uuid in &raid.spawned {
        let Some(key) = entity_key(store, uuid) else {
            continue;
        };
        if !mob::state(store, key).is_some_and(|state| !state.is_dead()) {
            continue;
        }
        if let Some(state) = mob::state_mut(store, key) {
            state.celebrating = true;
        }
        if let Some(data) = store.data_mut(key) {
            mob::sync_state_metadata(data);
        }
    }
    let (center_x, center_z) = (f64::from(raid.center[0]), f64::from(raid.center[2]));
    for player in players.values_mut() {
        let dx = player.pos[0] - center_x;
        let dz = player.pos[2] - center_z;
        if player.gamemode != 3 && dx.hypot(dz) <= VILLAGE_RANGE {
            player.apply_effect(MobEffectInstance::new(
                Effect::HeroOfTheVillage.id(),
                HERO_DURATION,
                0,
            ));
            super::recipe_unlock::push_plain(
                player.uuid,
                super::recipe_unlock::PlainEvent {
                    trigger: "minecraft:hero_of_the_village",
                    ..Default::default()
                },
            );
        }
    }
}

fn stop_celebration(raid: &Raid, store: &mut EntityStore) {
    for &uuid in &raid.spawned {
        let Some(key) = entity_key(store, uuid) else {
            continue;
        };
        if !mob::state(store, key).is_some_and(|state| state.celebrating) {
            continue;
        }
        if let Some(state) = mob::state_mut(store, key) {
            state.celebrating = false;
        }
        if let Some(data) = store.data_mut(key) {
            mob::sync_state_metadata(data);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Ground;

    impl BlockGetter for Ground {
        fn block_state(&self, _x: i32, y: i32, _z: i32) -> Option<u16> {
            ferrite_data::blocks::default_state(if y <= 63 { "stone" } else { "air" })
        }
    }

    #[test]
    fn waves_spawn_on_the_block_surface() {
        assert_eq!(surface_y(&Ground, 0, 0, 64), 64.0);
    }

    #[test]
    fn a_wave_spawns_as_one_group_on_the_outer_ring_with_difficulty_counts() {
        let mut raid = Raid::new([0, 64, 0], Dimension::Overworld, 0, 3);
        assert_eq!(raid.total_waves, 7, "Hard raids have seven groups");
        let mut store = EntityStore::default();
        let mut rng = Rng::new(9);
        spawn_wave(&mut raid, &mut store, &mut rng, &Ground, 3);
        // Hard wave 1: 4 pillagers plus 0..=2 bonus pillagers and 0..=2 bonus vindicators.
        assert!(
            (4..=8).contains(&raid.spawned.len()),
            "{}",
            raid.spawned.len()
        );
        let positions: Vec<_> = store
            .keys()
            .iter()
            .filter_map(|&key| store.pos(key))
            .collect();
        // One spawn point, on the 98-block ring a fresh raid cooldown asks for.
        assert!(
            positions
                .windows(2)
                .all(|w| w[0].x == w[1].x && w[0].z == w[1].z)
        );
        let distance = positions[0].x.hypot(positions[0].z);
        assert!((91.0..=105.0).contains(&distance), "{distance}");
        assert_eq!(positions[0].y, 64.0);
    }

    /// Flat ground with a few chosen blocks placed on it.
    struct Village(Vec<([i32; 3], u16)>);

    impl BlockGetter for Village {
        fn block_state(&self, x: i32, y: i32, z: i32) -> Option<u16> {
            self.0
                .iter()
                .find(|(pos, _)| *pos == [x, y, z])
                .map(|(_, id)| *id)
                .or_else(|| Ground.block_state(x, y, z))
        }
    }

    #[test]
    fn the_village_centre_is_the_average_of_the_points_of_interest() {
        let bell = ferrite_data::blocks::default_state("minecraft:bell").unwrap();
        let loom = ferrite_data::blocks::default_state("minecraft:loom").unwrap();
        let head = ferrite_data::blocks::state_id(
            "minecraft:red_bed",
            &[("part", "head"), ("facing", "north")],
        )
        .unwrap();
        let foot = ferrite_data::blocks::state_id(
            "minecraft:red_bed",
            &[("part", "foot"), ("facing", "north")],
        )
        .unwrap();
        // Only the bed's head counts, so the foot must not move the centre.
        let world = Village(vec![
            ([10, 64, 10], bell),
            ([30, 64, 10], loom),
            ([20, 64, 30], head),
            ([20, 64, 31], foot),
        ]);
        let centre = village_center(&world, [20.0, 64.0, 20.0]).unwrap();
        assert_eq!(centre, [20, 64, 16]);
        // Nothing within 64 blocks: no village, so no raid.
        assert_eq!(village_center(&world, [500.0, 64.0, 500.0]), None);
        assert_eq!(village_center(&Ground, [0.0, 64.0, 0.0]), None);
        // A point two sections from a bed is inside the village, three is not.
        let pois = village_pois(&world, [20, 64, 20], 64);
        assert!(is_village(&pois, [20 + 32, 64, 30]));
        assert!(!is_village(&pois, [20 + 64, 64, 30]));
    }

    #[test]
    fn a_hard_final_wave_sends_riders_on_its_ravagers_and_every_captain_wears_the_banner() {
        let _turn = super::super::ride::test_turn();
        let mut raid = Raid::new([0, 64, 0], Dimension::Overworld, 0, 3);
        let mut store = EntityStore::default();
        let mut rng = Rng::new(3);
        raid.wave = 6; // the seventh and last hard wave
        spawn_wave(&mut raid, &mut store, &mut rng, &Ground, 3);
        let kinds: Vec<MobKind> = store
            .keys()
            .iter()
            .filter_map(|&key| mob::state(&store, key).map(|s| s.kind))
            .collect();
        let ravagers = kinds.iter().filter(|k| **k == MobKind::Ravager).count();
        assert!(ravagers >= 2, "{kinds:?}");
        // The first ravager's rider is an evoker, the others' vindicators.
        let evokers_from_waves = ferrite_entity::raid::wave_raiders_for_difficulty(6, 3, false)
            .iter()
            .filter(|k| **k == MobKind::Evoker)
            .count();
        let evokers = kinds.iter().filter(|k| **k == MobKind::Evoker).count();
        assert!(evokers > evokers_from_waves, "{kinds:?}");
        // Exactly one captain, wearing the ominous banner that always drops.
        let captains: Vec<_> = store
            .keys()
            .iter()
            .filter(|&&key| mob::state(&store, key).is_some_and(|s| s.raid_captain))
            .collect();
        assert_eq!(captains.len(), 1);
        let data = store.data(*captains[0]).unwrap();
        assert!(
            data.equipment
                .get(ferrite_entity::EquipmentSlot::Head)
                .is_some_and(|banner| banner.name() == Some("minecraft:white_banner"))
        );
        assert_eq!(
            data.equipment
                .drop_chance(ferrite_entity::EquipmentSlot::Head),
            ferrite_entity::equipment::GUARANTEED_DROP_CHANCE
        );
    }

    #[test]
    fn an_empty_manager_does_no_work() {
        let mut manager = RaidManager::default();
        let mut store = EntityStore::default();
        let mut players = HashMap::new();
        let mut rng = Rng::new(1);
        manager.tick(
            &mut store,
            &mut players,
            &mut rng,
            &Ground,
            Dimension::Overworld,
            true,
            2,
        );
        assert!(manager.raids.is_empty());
    }

    #[test]
    fn live_raids_keep_ticking_when_the_raids_rule_is_off() {
        let mut manager = RaidManager::default();
        manager
            .raids
            .push(Raid::new([0, 64, 0], Dimension::Overworld, 0, 2));
        let mut store = EntityStore::default();
        let mut players = HashMap::new();
        let mut rng = Rng::new(1);
        manager.tick(
            &mut store,
            &mut players,
            &mut rng,
            &Ground,
            Dimension::Overworld,
            false,
            2,
        );
        assert_eq!(manager.raids.len(), 1);
        assert_eq!(manager.raids[0].ticks, 1);
    }

    #[test]
    fn a_raid_survives_the_nbt_round_trip() {
        let mut raid = Raid::new([10, 64, -20], Dimension::Overworld, 1, 2);
        raid.wave = 2;
        raid.ticks = 77;
        raid.next_wave = Some(123);
        raid.spawned.push(Uuid::from_u128(42));
        let saved = raid.to_nbt();
        let loaded = Raid::from_nbt(&saved).unwrap();
        assert_eq!(loaded.center, raid.center);
        assert_eq!(loaded.dimension, raid.dimension);
        assert_eq!(loaded.wave, 2);
        assert_eq!(loaded.total_waves, 6);
        assert_eq!(loaded.ticks, 77);
        assert_eq!(loaded.next_wave, Some(123));
        assert_eq!(loaded.spawned, raid.spawned);
    }

    #[test]
    fn raids_are_saved_per_dimension_and_an_empty_save_removes_the_file() {
        let dir = std::env::temp_dir().join(format!(
            "ferrite-raids-{}-{}",
            std::process::id(),
            Uuid::from_u128(7)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let mut raid = Raid::new([1, 2, 3], Dimension::Overworld, 0, 2);
        raid.spawned.push(Uuid::from_u128(9));
        save_raids(&dir, std::slice::from_ref(&raid)).unwrap();
        let loaded = load_raids(&dir);
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].center, [1, 2, 3]);
        assert_eq!(loaded[0].spawned, raid.spawned);
        save_raids(&dir, &[]).unwrap();
        assert!(load_raids(&dir).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn split_and_merge_keep_a_raid_with_its_village() {
        let mut manager = RaidManager::default();
        manager
            .raids
            .push(Raid::new([0, 64, 0], Dimension::Overworld, 0, 2));
        let other = manager.split(|pos| pos[0] >= 0);
        assert!(manager.raids.is_empty());
        assert_eq!(other.raids.len(), 1);
        manager.merge(other);
        assert_eq!(manager.raids.len(), 1);
        assert!(manager.near([10, 64, 10], Dimension::Overworld));
        assert!(!manager.near([10, 64, 10], Dimension::Nether));
    }
}
