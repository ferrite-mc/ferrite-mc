//! Fishing bobber (vanilla `FishingHook`): cast, fly, float, bite, hook an entity, reel in and
//! despawn.
//!
//! The bite timeline is `FishingHook.catchingFish` of the 26.3 jar: a 100 to 600 tick wait
//! (`Mth.nextInt`, inclusive) minus 100 ticks per Lure level, a 20 to 80 tick approach and a 20 to
//! 40 tick nibble. Rain (`Level.isRainingAt` above the bobber) and a roof (no full sky light)
//! change how fast those counters run. The cast, buoyancy, drag, open-water scan and the
//! Luck of the Sea level the loot context takes (`luck`) follow `FishingHook` too. Particles and
//! sounds are not produced here. Players cannot be hooked.
//! The rod animation is client-only and is not checked here.
//!
//! Vanilla marks the bobber as not serializable, so it is never saved; the region drops it
//! when its owner is gone.

use crate::metadata::fishing_hook as meta;
use crate::mob;
use crate::physics::{self, BlockGetter};
use crate::rng::Rng;
use crate::store::{EntityData, EntityRecord, EntityStore, Flags};
use crate::{EntityKey, allocate_id, random_uuid};
use ferrite_math::Vec3;
use ferrite_protocol::packets::play::MetaValue;
use std::sync::OnceLock;
use uuid::Uuid;

/// Ticks a bobber may rest on the ground before it is discarded.
pub const GROUND_LIFETIME: i32 = 1200;
/// Squared distance from the owner past which a bobber is discarded (`FishingHook` 32 blocks).
pub const MAX_DISTANCE_SQ: f64 = 1024.0;
const GRAVITY: f64 = 0.03;
const DRAG: f64 = 0.92;
const SIZE: f64 = 0.25;
const WAIT_MIN: i32 = 100;
/// `Mth.nextInt(random, 100, 600)` draws from `nextInt(600 - 100 + 1)`.
const WAIT_SPAN: i32 = 501;
const LURE_TICKS: i32 = 100;
const APPROACH_MIN: i32 = 20;
const APPROACH_SPAN: i32 = 61;
const NIBBLE_MIN: i32 = 20;
const NIBBLE_SPAN: i32 = 21;
/// Rod damage of a plain retrieve, a fish or junk, a pulled entity and a bobber on the ground.
pub const DAMAGE_CATCH: i32 = 1;
pub const DAMAGE_ENTITY: i32 = 5;
pub const DAMAGE_GROUND: i32 = 2;

/// Where a bobber is in its life.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// Flying or resting on land.
    Flying,
    /// Floating in water, waiting for a bite.
    Bobbing,
    /// Hooked into the entity with this network id.
    Hooked(i32),
}

/// The bobber fields that are not synched.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BobberState {
    pub owner: Uuid,
    pub phase: Phase,
    /// Ticks spent resting on the ground.
    pub grounded: i32,
    /// Ticks left of the nibble; positive while a fish is biting.
    pub nibble: i32,
    /// Ticks until a fish notices the bait; zero means none is scheduled.
    pub time_until_lured: i32,
    /// Ticks until the approaching fish bites; zero means none is approaching.
    pub time_until_hooked: i32,
    /// The rod's Lure level.
    pub lure: i32,
    /// Whether the bobber is currently in open water (`FishingHook.openWater`, 5×4×5 check).
    pub open_water: bool,
    /// Ticks the bobbing hook has spent out of water, 0 to 10 (`FishingHook.outOfWaterTime`).
    pub out_of_water_time: i32,
    /// Luck of the Sea level of the rod (`FishingHook.luck`); the loot context adds the player's
    /// own luck.
    pub luck: i32,
}

/// Entity type id of `minecraft:fishing_bobber`.
pub fn bobber_type() -> u16 {
    static KIND: OnceLock<u16> = OnceLock::new();
    *KIND.get_or_init(|| {
        ferrite_data::entity_props::by_name("fishing_bobber")
            .expect("vanilla has a fishing_bobber entity type")
            .id
    })
}

/// A bobber cast from `eye` along `yaw` and `pitch` (degrees) by the player `owner`, whose
/// network id goes in the spawn packet.
pub fn cast(
    owner: Uuid,
    owner_id: i32,
    eye: Vec3,
    yaw: f32,
    pitch: f32,
    lure: i32,
    rng: &mut Rng,
) -> EntityRecord {
    // `FishingHook(Player, Level, luck, lureSpeed)`: the bobber starts at the eye, 0.3 behind
    // the look direction, and flies along `(-sin, clamp(-tan(pitch), -5, 5), -cos)` rescaled to
    // `0.6 / length` plus a triangular spread of 0.5 +- 0.0103365 on every axis.
    let rad = std::f32::consts::PI / 180.0;
    let yaw_arg = -yaw * rad - std::f32::consts::PI;
    let cos_yaw = f64::from(yaw_arg.cos() as f32);
    let sin_yaw = f64::from(yaw_arg.sin() as f32);
    let cos_pitch = -f64::from((-pitch * rad).cos());
    let sin_pitch = f64::from((-pitch * rad).sin());
    let aim = Vec3::new(
        -sin_yaw,
        (-(sin_pitch / cos_pitch)).clamp(-5.0, 5.0),
        -cos_yaw,
    );
    let length = aim.length();
    let mut scale = || 0.6 / length + rng.triangle(0.5, 0.010_336_5);
    let vel = Vec3::new(aim.x * scale(), aim.y * scale(), aim.z * scale());
    let mut data = EntityData::new(allocate_id(), random_uuid(), bobber_type(), SIZE, SIZE);
    data.metadata.define(meta::HOOKED_ENTITY, MetaValue::Int(0));
    data.metadata
        .define(meta::BITING, MetaValue::Boolean(false));
    data.spawn_data = owner_id;
    // `Projectile` rotation follows the initial movement (`Mth.atan2` in degrees).
    data.yaw = (vel.x.atan2(vel.z) * 57.295_776_367_187_5) as f32;
    data.pitch = (vel.y.atan2(vel.x.hypot(vel.z)) * 57.295_776_367_187_5) as f32;
    data.bobber = Some(BobberState {
        owner,
        phase: Phase::Flying,
        grounded: 0,
        nibble: 0,
        time_until_lured: 0,
        time_until_hooked: 0,
        lure: lure.clamp(0, 5),
        open_water: true,
        out_of_water_time: 0,
        luck: 0,
    });
    EntityRecord {
        pos: Vec3::new(eye.x - sin_yaw * 0.3, eye.y, eye.z - cos_yaw * 0.3),
        vel,
        flags: Flags::default(),
        data,
    }
}

/// Key of the bobber `owner` has cast, if any.
pub fn find_for(store: &EntityStore, owner: Uuid) -> Option<EntityKey> {
    store.keys().iter().copied().find(|key| {
        store
            .data(*key)
            .and_then(|data| data.bobber)
            .is_some_and(|state| state.owner == owner)
            && store
                .flags(*key)
                .is_some_and(|flags| !flags.has(Flags::REMOVED))
    })
}

/// Flags a bobber removed.
pub fn discard(store: &mut EntityStore, key: EntityKey) {
    if let Some(flags) = store.flags_mut(key) {
        flags.set(Flags::REMOVED, true);
    }
}

/// Whether a fish is biting.
pub fn is_biting(data: &EntityData) -> bool {
    data.bobber.is_some_and(|state| state.nibble > 0)
}

fn sync(store: &mut EntityStore, key: EntityKey) {
    let Some(data) = store.data_mut(key) else {
        return;
    };
    let Some(state) = data.bobber else { return };
    let hooked = match state.phase {
        Phase::Hooked(id) => id + 1,
        _ => 0,
    };
    data.metadata
        .set(meta::HOOKED_ENTITY, MetaValue::Int(hooked));
    data.metadata
        .set(meta::BITING, MetaValue::Boolean(state.nibble > 0));
}

/// Advances one bobber one tick (dry weather). Returns `false` once it was discarded.
pub fn tick(
    store: &mut EntityStore,
    key: EntityKey,
    blocks: &impl BlockGetter,
    rng: &mut Rng,
) -> bool {
    tick_with_weather(store, key, blocks, false, rng)
}

/// Advances one bobber one tick with weather (`raining`). Returns `false` once it was discarded.
///
/// This is `FishingHook.tick` after the owner checks the region makes: the ground life counter,
/// the flying, hooked and bobbing states, buoyancy, gravity outside water, the move and the 0.92
/// drag.
pub fn tick_with_weather(
    store: &mut EntityStore,
    key: EntityKey,
    blocks: &impl BlockGetter,
    raining: bool,
    rng: &mut Rng,
) -> bool {
    let Some(mut state) = store.data(key).and_then(|data| data.bobber) else {
        return false;
    };
    if store
        .flags(key)
        .is_none_or(|flags| flags.has(Flags::REMOVED))
    {
        return false;
    }
    let on_ground = store
        .flags(key)
        .is_some_and(|flags| flags.has(Flags::ON_GROUND));
    if on_ground {
        state.grounded += 1;
        if state.grounded >= GROUND_LIFETIME {
            discard(store, key);
            return false;
        }
    } else {
        state.grounded = 0;
    }
    if let Phase::Hooked(id) = state.phase {
        let target = store.key_of(id).filter(|k| mob::is_mob(store, *k));
        match target.and_then(|k| Some((store.pos(k)?, store.data(k)?.height))) {
            Some((pos, height)) => {
                store.set_pos(key, Vec3::new(pos.x, pos.y + height * 0.8, pos.z));
                store.set_vel(key, Vec3::ZERO);
                store_state(store, key, state);
                sync(store, key);
                return true;
            }
            None => state.phase = Phase::Flying,
        }
    }
    let Some(pos) = store.pos(key) else {
        return false;
    };
    let bp = [
        pos.x.floor() as i32,
        pos.y.floor() as i32,
        pos.z.floor() as i32,
    ];
    let fluid_height = water_height(blocks, bp);
    let in_water = fluid_height > 0.0;
    let mut vel = store.vel(key).unwrap_or_default();
    match state.phase {
        Phase::Flying if in_water => {
            // `FLYING` and in water: damp the motion and start bobbing; nothing else this tick.
            store.set_vel(key, Vec3::new(vel.x * 0.3, vel.y * 0.2, vel.z * 0.3));
            state.phase = Phase::Bobbing;
            store_state(store, key, state);
            sync(store, key);
            return true;
        }
        Phase::Bobbing => {
            let mut d = pos.y + vel.y - f64::from(bp[1]) - f64::from(fluid_height);
            if d.abs() < 0.01 {
                d += d.signum() * 0.1;
            }
            vel = Vec3::new(
                vel.x * 0.9,
                vel.y - d * f64::from(rng.next_f32()) * 0.2,
                vel.z * 0.9,
            );
            state.open_water = if state.nibble <= 0 && state.time_until_hooked <= 0 {
                true
            } else {
                state.open_water && state.out_of_water_time < 10 && calculate_open_water(blocks, bp)
            };
            if in_water {
                state.out_of_water_time = (state.out_of_water_time - 1).max(0);
                if state.nibble > 0 {
                    vel.y += -0.1 * f64::from(rng.next_f32()) * f64::from(rng.next_f32());
                }
                catch_fish(&mut state, blocks, bp, raining, rng);
            } else {
                state.out_of_water_time = (state.out_of_water_time + 1).min(10);
            }
        }
        _ => {}
    }
    if !in_water && !on_ground {
        vel.y -= GRAVITY;
    }
    store.set_vel(key, vel);
    physics::move_entity(store, key, vel, blocks);
    let flags = store.flags(key);
    let collided =
        flags.is_some_and(|f| f.has(Flags::ON_GROUND) || f.has(Flags::HORIZONTAL_COLLISION));
    let mut vel = store.vel(key).unwrap_or_default();
    if state.phase == Phase::Flying && collided {
        vel = Vec3::ZERO;
    }
    store.set_vel(key, Vec3::new(vel.x * DRAG, vel.y * DRAG, vel.z * DRAG));
    if state.phase == Phase::Flying {
        // `checkCollision`: hook the first mob the bobber touches.
        if let Some(bbox) = store.bbox(key)
            && let Some(target) = store
                .query_vec(bbox)
                .into_iter()
                .find(|other| *other != key && mob::is_mob(store, *other))
            && let Some(id) = store.data(target).map(|data| data.id)
        {
            state.phase = Phase::Hooked(id);
        }
    }
    store_state(store, key, state);
    sync(store, key);
    true
}

/// `FluidState.getHeight` of the water at `bp`: the block's own level over 9, or 1 under more
/// water; 0 when the block holds no water.
fn water_height(blocks: &impl BlockGetter, bp: [i32; 3]) -> f32 {
    let amount = |x: i32, y: i32, z: i32| {
        blocks
            .block_state(x, y, z)
            .filter(|state| usize::from(*state) < ferrite_data::blocks::STATE_COUNT)
            .and_then(|state| ferrite_data::block_props::get(state).fluid)
            .and_then(|(kind, amount, _)| {
                matches!(
                    kind,
                    ferrite_data::block_props::FluidKind::Water
                        | ferrite_data::block_props::FluidKind::FlowingWater
                )
                .then_some(amount)
            })
    };
    match amount(bp[0], bp[1], bp[2]) {
        None => 0.0,
        Some(_) if amount(bp[0], bp[1] + 1, bp[2]).is_some() => 1.0,
        Some(amount) => amount as f32 / 9.0,
    }
}

fn store_state(store: &mut EntityStore, key: EntityKey, state: BobberState) {
    if let Some(data) = store.data_mut(key) {
        data.bobber = Some(state);
    }
}

/// Vanilla `FishingHook.OpenWaterType` classification for a single block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OpenWaterType {
    AboveWater,
    InsideWater,
    Invalid,
}

fn open_water_type(blocks: &impl BlockGetter, x: i32, y: i32, z: i32) -> OpenWaterType {
    let Some(st) = blocks.block_state(x, y, z) else {
        return OpenWaterType::AboveWater;
    };
    let props = ferrite_data::block_props::get(st);
    if props.is_air
        || ferrite_data::blocks::state(st).is_some_and(|(n, _)| n == "minecraft:lily_pad")
    {
        return OpenWaterType::AboveWater;
    }
    if props
        .fluid
        .is_some_and(|(kind, _, _)| kind == ferrite_data::block_props::FluidKind::Water)
        && ferrite_data::block_props::collision_shape(st).is_empty()
    {
        return OpenWaterType::InsideWater;
    }
    OpenWaterType::Invalid
}

/// Vanilla `FishingHook.calculateOpenWater`: checks the 5×4×5 area around `center` (`dx, dz in
/// -2..=2`, `dy in -1..=2`) for treasure-eligible open water.
pub fn calculate_open_water(blocks: &impl BlockGetter, center: [i32; 3]) -> bool {
    let mut prev = OpenWaterType::Invalid;
    for dy in -1..=2 {
        let mut layer = OpenWaterType::Invalid;
        for dz in -2..=2 {
            for dx in -2..=2 {
                let t = open_water_type(blocks, center[0] + dx, center[1] + dy, center[2] + dz);
                if t == OpenWaterType::Invalid {
                    return false;
                }
                if layer == OpenWaterType::Invalid {
                    layer = t;
                } else if layer != t {
                    return false;
                }
            }
        }
        match layer {
            // The lowest checked layer cannot be dry, and a dry layer needs water below it.
            OpenWaterType::AboveWater if prev == OpenWaterType::Invalid => return false,
            OpenWaterType::InsideWater if prev == OpenWaterType::AboveWater => return false,
            _ => {}
        }
        prev = layer;
    }
    true
}

/// Whether the column above `(x, y, z)` has no block in the way of the sky up to the build
/// limit. Worlds that know their light use [`BlockGetter::sky_light`] instead (see
/// [`sees_sky`]).
pub fn can_see_sky(blocks: &impl BlockGetter, x: i32, y: i32, z: i32) -> bool {
    for dy in 1..=(320 - y).max(0) {
        if let Some(st) = blocks.block_state(x, y + dy, z)
            && !ferrite_data::block_props::get(st).is_air
        {
            return false;
        }
    }
    true
}

/// `BlockAndLightGetter.canSeeSky(pos)`: full sky light (15) at `pos`.
fn sees_sky(blocks: &impl BlockGetter, pos: [i32; 3]) -> bool {
    blocks.sky_light_level(pos[0], pos[1], pos[2]).map_or_else(
        || can_see_sky(blocks, pos[0], pos[1] - 1, pos[2]),
        |l| l >= 15,
    )
}

/// `FishingHook.catchingFish`: the counters run `step` per tick (faster in rain under open sky,
/// stalled half the time under a roof), then one phase advances: the nibble counts down, the
/// approaching fish nears, the lure timer runs, or a new wait is rolled.
fn catch_fish(
    state: &mut BobberState,
    blocks: &impl BlockGetter,
    bp: [i32; 3],
    raining: bool,
    rng: &mut Rng,
) {
    let above = [bp[0], bp[1] + 1, bp[2]];
    let mut step = 1;
    if rng.next_f32() < 0.25
        && raining
        && blocks
            .rain_at(above[0], above[1], above[2])
            .unwrap_or_else(|| sees_sky(blocks, above))
    {
        step += 1;
    }
    if rng.next_f32() < 0.5 && !sees_sky(blocks, above) {
        step -= 1;
    }
    if state.nibble > 0 {
        state.nibble -= 1;
        if state.nibble <= 0 {
            state.time_until_lured = 0;
            state.time_until_hooked = 0;
        }
    } else if state.time_until_hooked > 0 {
        state.time_until_hooked -= step;
        if state.time_until_hooked <= 0 {
            state.nibble = NIBBLE_MIN + rng.next_int(NIBBLE_SPAN);
        }
    } else if state.time_until_lured > 0 {
        state.time_until_lured -= step;
        if state.time_until_lured <= 0 {
            state.time_until_hooked = APPROACH_MIN + rng.next_int(APPROACH_SPAN);
        }
    } else {
        state.time_until_lured = WAIT_MIN + rng.next_int(WAIT_SPAN) - state.lure * LURE_TICKS;
    }
}

/// What reeling in a bobber did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reel {
    /// A fish was biting: roll the catch.
    Caught { damage: i32 },
    /// An entity was hooked and has been pulled toward the owner.
    Pulled { target: EntityKey, damage: i32 },
    /// Nothing came of it.
    Empty { damage: i32 },
}

impl Reel {
    /// Durability the rod loses.
    pub fn damage(self) -> i32 {
        match self {
            Self::Caught { damage } | Self::Pulled { damage, .. } | Self::Empty { damage } => {
                damage
            }
        }
    }
}

/// `FishingHook.retrieve`: reels the bobber in toward `owner_pos` and discards it.
pub fn reel(store: &mut EntityStore, key: EntityKey, owner_pos: Vec3) -> Option<Reel> {
    let state = store.data(key).and_then(|data| data.bobber)?;
    let pos = store.pos(key)?;
    let outcome = match state.phase {
        Phase::Hooked(id) => match store.key_of(id) {
            Some(target) if mob::is_mob(store, target) => {
                // `FishingHook.pullEntity`: a tenth of the way to the owner, with a lift.
                let at = store.pos(target).unwrap_or(pos);
                let pull = Vec3::new(
                    (owner_pos.x - at.x) * 0.1,
                    (owner_pos.y - at.y) * 0.1 + ((owner_pos - at).length()).sqrt() * 0.08,
                    (owner_pos.z - at.z) * 0.1,
                );
                let vel = store.vel(target).unwrap_or_default();
                store.set_vel(target, vel + pull);
                Reel::Pulled {
                    target,
                    damage: DAMAGE_ENTITY,
                }
            }
            _ => Reel::Empty { damage: 0 },
        },
        _ if state.nibble > 0 && state.phase == Phase::Bobbing => Reel::Caught {
            damage: DAMAGE_CATCH,
        },
        _ if store
            .flags(key)
            .is_some_and(|flags| flags.has(Flags::ON_GROUND)) =>
        {
            Reel::Empty {
                damage: DAMAGE_GROUND,
            }
        }
        _ => Reel::Empty { damage: 0 },
    };
    discard(store, key);
    Some(outcome)
}

/// Velocity that carries a catch from the bobber to the owner (`FishingHook.retrieve`).
pub fn catch_velocity(from: Vec3, to: Vec3) -> Vec3 {
    let delta = to - from;
    Vec3::new(
        delta.x * 0.1,
        delta.y * 0.1 + delta.length().sqrt() * 0.08,
        delta.z * 0.1,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Open air with water filling every block below `surface`, and stone below `floor`.
    struct Pond {
        surface: i32,
        floor: i32,
    }

    impl BlockGetter for Pond {
        fn block_state(&self, _x: i32, y: i32, _z: i32) -> Option<u16> {
            let name = if y < self.floor {
                "stone"
            } else if y < self.surface {
                "water"
            } else {
                "air"
            };
            ferrite_data::blocks::default_state(name)
        }
    }

    const OWNER: Uuid = Uuid::from_u128(7);

    fn cast_up(rng: &mut Rng) -> EntityRecord {
        cast(OWNER, 3, Vec3::new(0.5, 64.0, 0.5), 0.0, 0.0, 0, rng)
    }

    #[test]
    fn a_cast_makes_a_bobber_entity_that_names_its_owner_in_the_spawn_data() {
        let record = cast_up(&mut Rng::new(1));
        assert_eq!(record.data.kind, bobber_type());
        assert_eq!(record.data.spawn_data, 3);
        assert_eq!(record.data.bobber.unwrap().owner, OWNER);
        assert!(record.vel.z > 1.0, "thrown along the look direction");
        assert!(record.data.metadata.non_default().is_empty());
    }

    #[test]
    fn a_bobber_flies_lands_in_water_and_settles_at_the_surface() {
        let pond = Pond {
            surface: 60,
            floor: 50,
        };
        let mut rng = Rng::new(2);
        let mut store = EntityStore::default();
        let mut record = cast_up(&mut rng);
        record.vel = Vec3::new(0.0, 0.0, 0.2);
        let key = store.insert(record);
        for _ in 0..200 {
            assert!(tick(&mut store, key, &pond, &mut rng));
        }
        let state = store.data(key).unwrap().bobber.unwrap();
        assert_eq!(state.phase, Phase::Bobbing);
        let y = store.pos(key).unwrap().y;
        assert!((59.0..61.0).contains(&y), "floats at the surface, y = {y}");
        assert!(store.vel(key).unwrap().y.abs() < 0.1);
    }

    fn bobbing(rng: &mut Rng, lure: i32) -> (EntityStore, EntityKey, Pond) {
        let pond = Pond {
            surface: 60,
            floor: 50,
        };
        let mut store = EntityStore::default();
        let mut record = cast(OWNER, 3, Vec3::new(0.5, 59.6, 0.5), 0.0, 0.0, lure, rng);
        record.vel = Vec3::ZERO;
        let key = store.insert(record);
        for _ in 0..5 {
            tick(&mut store, key, &pond, rng);
        }
        assert_eq!(
            store.data(key).unwrap().bobber.unwrap().phase,
            Phase::Bobbing
        );
        (store, key, pond)
    }

    #[test]
    fn a_fish_bites_within_the_vanilla_window_and_the_bite_is_synched() {
        let mut rng = Rng::new(5);
        let (mut store, key, pond) = bobbing(&mut rng, 0);
        let mut first_bite = None;
        for t in 0..800 {
            tick(&mut store, key, &pond, &mut rng);
            if is_biting(store.data(key).unwrap()) {
                first_bite = Some(t);
                break;
            }
        }
        let t = first_bite.expect("a fish bites");
        // Wait 100-600, approach 20-80, so the bite comes between 120 and 680 ticks in.
        assert!((120..=690).contains(&t), "bit at tick {t}");
        let sent = store.data(key).unwrap().metadata.non_default();
        assert!(
            sent.iter()
                .any(|e| e.index == meta::BITING && e.value == MetaValue::Boolean(true))
        );
        // The nibble ends and the flag clears again.
        for _ in 0..NIBBLE_MIN + NIBBLE_SPAN + 1 {
            tick(&mut store, key, &pond, &mut rng);
        }
        assert!(!is_biting(store.data(key).unwrap()));
    }

    #[test]
    fn lure_shortens_the_wait() {
        let first_bite = |lure| {
            let mut rng = Rng::new(9);
            let (mut store, key, pond) = bobbing(&mut rng, lure);
            for t in 0..800 {
                tick(&mut store, key, &pond, &mut rng);
                if is_biting(store.data(key).unwrap()) {
                    return t;
                }
            }
            panic!("no bite");
        };
        assert!(first_bite(3) < first_bite(0));
    }

    #[test]
    fn reeling_a_biting_bobber_catches_and_discards_it() {
        let mut rng = Rng::new(5);
        let (mut store, key, pond) = bobbing(&mut rng, 0);
        while !is_biting(store.data(key).unwrap()) {
            tick(&mut store, key, &pond, &mut rng);
        }
        let reel = reel(&mut store, key, Vec3::new(0.5, 64.0, 5.5)).unwrap();
        assert_eq!(
            reel,
            Reel::Caught {
                damage: DAMAGE_CATCH
            }
        );
        assert!(store.flags(key).unwrap().has(Flags::REMOVED));
        assert_eq!(find_for(&store, OWNER), None);
    }

    #[test]
    fn reeling_with_no_bite_catches_nothing_and_on_the_ground_costs_two() {
        let mut rng = Rng::new(5);
        let (mut store, key, _) = bobbing(&mut rng, 0);
        assert_eq!(
            reel(&mut store, key, Vec3::ZERO),
            Some(Reel::Empty { damage: 0 })
        );
        // A bobber that landed on stone.
        let stone = Pond {
            surface: 0,
            floor: 64,
        };
        let mut store = EntityStore::default();
        let mut record = cast_up(&mut rng);
        record.vel = Vec3::ZERO;
        record.pos = Vec3::new(0.5, 66.0, 0.5);
        let key = store.insert(record);
        for _ in 0..30 {
            tick(&mut store, key, &stone, &mut rng);
        }
        assert!(store.flags(key).unwrap().has(Flags::ON_GROUND));
        assert_eq!(
            reel(&mut store, key, Vec3::ZERO),
            Some(Reel::Empty {
                damage: DAMAGE_GROUND
            })
        );
    }

    #[test]
    fn a_bobber_resting_on_land_is_discarded_after_a_minute() {
        let stone = Pond {
            surface: 0,
            floor: 64,
        };
        let mut rng = Rng::new(5);
        let mut store = EntityStore::default();
        let mut record = cast_up(&mut rng);
        record.vel = Vec3::ZERO;
        record.pos = Vec3::new(0.5, 64.0, 0.5);
        let key = store.insert(record);
        let mut alive = 0;
        while tick(&mut store, key, &stone, &mut rng) {
            alive += 1;
            assert!(alive < GROUND_LIFETIME + 20, "never discarded");
        }
        assert!(alive >= GROUND_LIFETIME - 5, "discarded too early: {alive}");
        assert!(store.flags(key).unwrap().has(Flags::REMOVED));
        // A discarded bobber no longer ticks.
        assert!(!tick(&mut store, key, &stone, &mut rng));
    }

    #[test]
    fn a_bobber_hooks_a_mob_it_touches_and_reeling_pulls_the_mob_to_the_owner() {
        use crate::mob::{MobKind, new_mob};
        let air = Pond {
            surface: 0,
            floor: 0,
        };
        let mut rng = Rng::new(5);
        let mut store = EntityStore::default();
        let mut cow = new_mob(MobKind::Cow, Vec3::new(0.5, 64.0, 3.5), &mut rng);
        cow.flags.set(Flags::NO_GRAVITY, true);
        let cow_id = cow.data.id;
        let cow_key = store.insert(cow);
        let mut record = cast_up(&mut rng);
        record.vel = Vec3::new(0.0, 0.0, 0.5);
        record.pos = Vec3::new(0.5, 64.2, 1.0);
        let key = store.insert(record);
        for _ in 0..20 {
            tick(&mut store, key, &air, &mut rng);
            if matches!(
                store.data(key).unwrap().bobber.unwrap().phase,
                Phase::Hooked(_)
            ) {
                break;
            }
        }
        assert_eq!(
            store.data(key).unwrap().bobber.unwrap().phase,
            Phase::Hooked(cow_id)
        );
        // The hooked id is synched as id + 1.
        tick(&mut store, key, &air, &mut rng);
        assert_eq!(
            store.data(key).unwrap().metadata.get(meta::HOOKED_ENTITY),
            Some(&MetaValue::Int(cow_id + 1))
        );
        let before = store.vel(cow_key).unwrap();
        let owner = Vec3::new(0.5, 64.0, -6.0);
        let result = reel(&mut store, key, owner).unwrap();
        assert_eq!(
            result,
            Reel::Pulled {
                target: cow_key,
                damage: DAMAGE_ENTITY
            }
        );
        assert!(
            store.vel(cow_key).unwrap().z < before.z,
            "pulled toward the owner"
        );
    }

    #[test]
    fn a_hooked_mob_that_disappears_frees_the_bobber() {
        use crate::mob::{MobKind, new_mob};
        let air = Pond {
            surface: 0,
            floor: 0,
        };
        let mut rng = Rng::new(5);
        let mut store = EntityStore::default();
        let mut cow = new_mob(MobKind::Cow, Vec3::new(0.5, 64.0, 1.0), &mut rng);
        cow.flags.set(Flags::NO_GRAVITY, true);
        let cow_key = store.insert(cow);
        let mut record = cast_up(&mut rng);
        record.vel = Vec3::ZERO;
        record.pos = Vec3::new(0.5, 64.2, 1.0);
        let key = store.insert(record);
        tick(&mut store, key, &air, &mut rng);
        assert!(matches!(
            store.data(key).unwrap().bobber.unwrap().phase,
            Phase::Hooked(_)
        ));
        mob::kill(&mut store, cow_key);
        tick(&mut store, key, &air, &mut rng);
        assert_eq!(
            store.data(key).unwrap().bobber.unwrap().phase,
            Phase::Flying
        );
        assert_eq!(
            store.data(key).unwrap().metadata.get(meta::HOOKED_ENTITY),
            Some(&MetaValue::Int(0))
        );
    }

    #[test]
    fn open_water_sky_and_rain_affect_bobber() {
        let deep_pond = Pond {
            surface: 65,
            floor: 60,
        };
        assert!(calculate_open_water(&deep_pond, [0, 64, 0]));
        assert!(can_see_sky(&deep_pond, 0, 64, 0));

        // Shallow 1-deep pond fails the dy=-1 open-water check (stone at y=63).
        let shallow = Pond {
            surface: 65,
            floor: 64,
        };
        assert!(!calculate_open_water(&shallow, [0, 64, 0]));

        // Rain speeds up `time_until_lured` compared to dry weather.
        let mut dry_state = BobberState {
            owner: Uuid::nil(),
            phase: Phase::Bobbing,
            grounded: 0,
            nibble: 0,
            time_until_lured: 200,
            time_until_hooked: 0,
            lure: 0,
            open_water: true,
            out_of_water_time: 0,
            luck: 0,
        };
        let mut rain_state = dry_state;
        let mut rng_dry = Rng::new(42);
        let mut rng_rain = Rng::new(42);
        for _ in 0..80 {
            catch_fish(&mut dry_state, &deep_pond, [0, 64, 0], false, &mut rng_dry);
            catch_fish(&mut rain_state, &deep_pond, [0, 64, 0], true, &mut rng_rain);
        }
        assert!(rain_state.time_until_lured < dry_state.time_until_lured);
    }

    fn state_with(nibble: i32, lured: i32, hooked: i32, lure: i32) -> BobberState {
        BobberState {
            owner: Uuid::nil(),
            phase: Phase::Bobbing,
            grounded: 0,
            nibble,
            time_until_lured: lured,
            time_until_hooked: hooked,
            lure,
            open_water: true,
            out_of_water_time: 0,
            luck: 0,
        }
    }

    #[test]
    fn the_approach_timer_runs_faster_in_rain_and_a_nibble_ends_the_bite() {
        let pond = Pond {
            surface: 65,
            floor: 60,
        };
        // Approaching fish: dry decrements by at most one per tick, and the fish bites at <= 0.
        let mut dry = state_with(0, 0, 3, 0);
        let mut rng = Rng::new(1);
        let mut ticks = 0;
        while dry.nibble == 0 {
            catch_fish(&mut dry, &pond, [0, 64, 0], false, &mut rng);
            ticks += 1;
            assert!(ticks < 50);
        }
        assert!((NIBBLE_MIN..NIBBLE_MIN + NIBBLE_SPAN).contains(&dry.nibble));
        // When the nibble runs out both timers reset so a new wait is rolled.
        let mut nibbling = state_with(1, 7, 9, 0);
        catch_fish(&mut nibbling, &pond, [0, 64, 0], false, &mut rng);
        assert_eq!(
            (
                nibbling.nibble,
                nibbling.time_until_lured,
                nibbling.time_until_hooked
            ),
            (0, 0, 0)
        );
    }

    #[test]
    fn a_new_wait_is_rolled_inclusively_and_lure_is_not_clamped() {
        let pond = Pond {
            surface: 65,
            floor: 60,
        };
        let mut rng = Rng::new(3);
        let (mut lo, mut hi) = (i32::MAX, i32::MIN);
        for _ in 0..4000 {
            let mut state = state_with(0, 0, 0, 0);
            catch_fish(&mut state, &pond, [0, 64, 0], false, &mut rng);
            lo = lo.min(state.time_until_lured);
            hi = hi.max(state.time_until_lured);
        }
        assert!(lo >= 100 && hi <= 600, "{lo}..{hi}");
        assert!(
            hi > 590 && lo < 110,
            "covers the 100..=600 span: {lo}..{hi}"
        );
        // Lure V (500 ticks) can roll a wait of zero or less, which vanilla then re-rolls.
        let mut state = state_with(0, 0, 0, 5);
        catch_fish(&mut state, &pond, [0, 64, 0], false, &mut rng);
        assert!(state.time_until_lured <= 100);
    }

    #[test]
    fn the_cast_flies_along_the_look_direction_at_vanilla_speed() {
        let mut rng = Rng::new(11);
        let eye = Vec3::new(0.5, 65.62, 0.5);
        let record = cast(OWNER, 3, eye, 0.0, 0.0, 0, &mut rng);
        // Facing +z: `0.6 / 1 + triangle(0.5, 0.0103365)` along z, nothing sideways or up.
        assert!(
            (1.0896..=1.1104).contains(&record.vel.z),
            "{:?}",
            record.vel
        );
        assert!(record.vel.y.abs() < 1.0e-5);
        assert!(record.vel.x.abs() < 1.0e-5);
        // The bobber starts 0.3 in front of the player at eye height.
        assert!((record.pos.z - 0.8).abs() < 1.0e-6 && (record.pos.y - eye.y).abs() < 1.0e-9);
        // Looking 45 degrees up the vertical part equals the horizontal part.
        let up = cast(OWNER, 3, eye, 0.0, -45.0, 0, &mut rng);
        assert!((up.vel.y - up.vel.z).abs() < 0.03, "{:?}", up.vel);
    }

    #[test]
    fn the_lowest_open_water_layer_cannot_be_dry() {
        // Water only below y = 61: the layer at dy = -1 is air above the water.
        let pond = Pond {
            surface: 61,
            floor: 50,
        };
        assert!(!calculate_open_water(&pond, [0, 63, 0]));
        assert!(calculate_open_water(&pond, [0, 60, 0]));
    }
}
