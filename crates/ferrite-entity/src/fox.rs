//! Fox special behaviour (vanilla 26.3 `Fox`, `FoxPounceGoal`, `StalkPreyGoal`):
//!
//! - **Prey hunting & pounce**: hunts nearby chickens and rabbits within 12 blocks. Inside
//!   `2.0..=6.0` blocks on the ground with line of sight, crouches for `CROUCH_TICKS = 15` ticks
//!   and then pounces with vanilla `FoxPounceGoal.start()` velocity
//!   (`vel + Vec3(dir.x * 0.8, 0.9, dir.z * 0.8)`). Bites prey in melee reach for
//!   `MobKind::Fox.attack_damage()` (2.0).
//! - **Fleeing players**: flees nearby players within `FOX_FLEE_RADIUS = 16.0` blocks at
//!   `FOX_FLEE_SPEED = 1.6` when not tempted.

use crate::EntityKey;
use crate::ai::{MELEE_COOLDOWN, Target};
use crate::mob::{self, MobKind};
use crate::physics::BlockGetter;
use crate::store::EntityStore;
use ferrite_math::Vec3;
use uuid::Uuid;

/// Prey detection range for a fox.
pub const PREY_RANGE: f64 = 12.0;
/// Distance band in which a fox crouches and pounces toward prey.
pub const POUNCE_MIN_DIST: f64 = 2.0;
pub const POUNCE_MAX_DIST: f64 = 6.0;
/// Ticks spent crouching before launching the pounce.
pub const CROUCH_TICKS: u16 = 15;
/// Cooldown after a pounce before crouching again.
pub const POUNCE_COOLDOWN: u16 = 40;
/// Melee reach for biting prey.
pub const BITE_REACH: f64 = 1.6;
/// Vanilla `FoxPounceGoal.start()` horizontal and vertical impulse.
pub const POUNCE_XZ: f64 = 0.8;
pub const POUNCE_Y: f64 = 0.9;
/// Distance at which an untrusted fox flees a player.
pub const FOX_FLEE_RADIUS: f64 = 16.0;
pub const FOX_FLEE_SPEED: f64 = 1.6;

/// Inserts a trusted player the way `Fox.addTrustedEntity` does: the first free slot, otherwise
/// the second slot is overwritten.
pub fn insert_trusted(slots: &mut [Option<Uuid>; 2], player: Uuid) {
    if slots[0].is_some() {
        slots[1] = Some(player);
    } else {
        slots[0] = Some(player);
    }
}

/// Whether a fox trusts `player` (`Fox.trusts`).
pub fn trusts(store: &EntityStore, key: EntityKey, player: Uuid) -> bool {
    mob::state(store, key).is_some_and(|state| state.trusted.contains(&Some(player)))
}

/// Adds a trusted player to the fox at `key`. Returns `false` when `key` is not a fox.
pub fn add_trusted(store: &mut EntityStore, key: EntityKey, player: Uuid) -> bool {
    let Some(state) = mob::state_mut(store, key) else {
        return false;
    };
    if state.kind != MobKind::Fox {
        return false;
    }
    insert_trusted(&mut state.trusted, player);
    true
}

const PHASE_IDLE: u8 = 0;
const PHASE_CROUCH: u8 = 1;

/// Outcome of one fox special-AI tick.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FoxStep {
    /// No special movement; fall back to normal passive goals.
    Idle,
    /// Fleeing a nearby player along `(dx, dz)` at `FOX_FLEE_SPEED`.
    Flee { away: Vec3 },
    /// Stalking/walking toward prey at `target`.
    Stalk { target: Vec3 },
    /// Crouching in place before pouncing at `target`.
    Crouching { target: Vec3 },
    /// Pounced this tick (velocity already applied to the store).
    Pounced { target: Vec3 },
}

/// Vanilla prey kinds modelled in Ferrite (`Chicken`, `Rabbit`, baby `Turtle`).
pub fn is_fox_prey(kind: MobKind, age: i32) -> bool {
    matches!(kind, MobKind::Chicken | MobKind::Rabbit) || (kind == MobKind::Turtle && age < 0)
}

/// Computes the vanilla `FoxPounceGoal.start()` velocity update.
pub fn pounce_velocity(current: Vec3, from: Vec3, target: Vec3) -> Vec3 {
    let dir = (target - from).normalize();
    Vec3::new(
        current.x + dir.x * POUNCE_XZ,
        current.y + POUNCE_Y,
        current.z + dir.z * POUNCE_XZ,
    )
}

/// Runs one tick of a fox's flee, stalk, pounce, and bite behaviour.
pub fn tick_fox(
    store: &mut EntityStore,
    key: EntityKey,
    blocks: &impl BlockGetter,
    players: &[Target],
    start: Vec3,
    on_ground: bool,
) -> FoxStep {
    tick_fox_with_sneaking(store, key, blocks, players, |_| false, start, on_ground)
}

/// Runs one tick of a fox's flee, stalk, pounce, and bite behaviour, ignoring sneaking players
/// per vanilla `Fox.AVOID_PLAYERS`.
pub fn tick_fox_with_sneaking(
    store: &mut EntityStore,
    key: EntityKey,
    blocks: &impl BlockGetter,
    players: &[Target],
    is_sneaking: impl Fn(Uuid) -> bool,
    start: Vec3,
    on_ground: bool,
) -> FoxStep {
    let (phase, timer, cooldown) = {
        let Some(state) = mob::state_mut(store, key) else {
            return FoxStep::Idle;
        };
        state.special_cooldown = state.special_cooldown.saturating_sub(1);
        (state.ram_phase, state.special_timer, state.special_cooldown)
    };

    let trusted = mob::state(store, key).map_or([None, None], |state| state.trusted);

    // A trusted or sneaking player is ignored (`Fox.AVOID_PLAYERS`).
    if let Some(nearest) = players
        .iter()
        .filter(|p| {
            let dx = p.pos.x - start.x;
            let dz = p.pos.z - start.z;
            !trusted.contains(&Some(p.uuid))
                && !is_sneaking(p.uuid)
                && dx * dx + dz * dz <= FOX_FLEE_RADIUS * FOX_FLEE_RADIUS
                && (p.pos.y - start.y).abs() <= 4.0
        })
        .min_by(|a, b| {
            let da = (a.pos.x - start.x).powi(2) + (a.pos.z - start.z).powi(2);
            let db = (b.pos.x - start.x).powi(2) + (b.pos.z - start.z).powi(2);
            da.total_cmp(&db)
        })
    {
        reset_crouch(store, key);
        let away = Vec3::new(start.x - nearest.pos.x, 0.0, start.z - nearest.pos.z);
        return FoxStep::Flee { away };
    }

    // Hunt nearest prey in the same region.
    let Some((prey_key, prey_pos)) = nearest_prey(store, key, start) else {
        reset_crouch(store, key);
        return FoxStep::Idle;
    };

    let dx = prey_pos.x - start.x;
    let dz = prey_pos.z - start.z;
    let horiz = (dx * dx + dz * dz).sqrt();

    if horiz <= BITE_REACH && (prey_pos.y - start.y).abs() <= 1.5 {
        reset_crouch(store, key);
        let ready = mob::state(store, key).is_some_and(|s| s.attack_cooldown == 0);
        if ready {
            mob::hurt(store, prey_key, MobKind::Fox.attack_damage(), Some(start));
            if let Some(state) = mob::state_mut(store, key) {
                state.attack_cooldown = MELEE_COOLDOWN;
            }
        }
        return FoxStep::Stalk { target: prey_pos };
    }

    let eye = f64::from(MobKind::Fox.props().eye_height);
    let in_pounce_band = (POUNCE_MIN_DIST..=POUNCE_MAX_DIST).contains(&horiz);
    let has_los = crate::ai::has_line_of_sight(blocks, start, eye, prey_pos);

    if phase == PHASE_CROUCH {
        if !on_ground || !in_pounce_band || !has_los {
            reset_crouch(store, key);
            return FoxStep::Stalk { target: prey_pos };
        }
        if timer <= 1 {
            let cur = store.vel(key).unwrap_or_default();
            store.set_vel(key, pounce_velocity(cur, start, prey_pos));
            if let Some(state) = mob::state_mut(store, key) {
                state.ram_phase = PHASE_IDLE;
                state.special_timer = 0;
                state.special_cooldown = POUNCE_COOLDOWN;
                state.fox_crouching = false;
            }
            return FoxStep::Pounced { target: prey_pos };
        }
        if let Some(state) = mob::state_mut(store, key) {
            state.special_timer = timer - 1;
        }
        return FoxStep::Crouching { target: prey_pos };
    }

    if on_ground && cooldown == 0 && in_pounce_band && has_los {
        if let Some(state) = mob::state_mut(store, key) {
            state.ram_phase = PHASE_CROUCH;
            state.special_timer = CROUCH_TICKS;
            state.fox_crouching = true;
        }
        return FoxStep::Crouching { target: prey_pos };
    }

    FoxStep::Stalk { target: prey_pos }
}

/// Finds a harvestable `minecraft:sweet_berry_bush` (`age >= 2`) adjacent to the fox.
pub fn find_sweet_berry_bush(blocks: &impl BlockGetter, start: Vec3) -> Option<[i32; 3]> {
    let bx = start.x.floor() as i32;
    let by = start.y.floor() as i32;
    let bz = start.z.floor() as i32;
    for dx in -1..=1 {
        for dy in 0..=1 {
            for dz in -1..=1 {
                let pos = [bx + dx, by + dy, bz + dz];
                if let Some(state) = blocks.block_state(pos[0], pos[1], pos[2])
                    && let Some((name, props)) = ferrite_data::blocks::state(state)
                    && name == "minecraft:sweet_berry_bush"
                    && props
                        .iter()
                        .find(|(k, _)| *k == "age")
                        .and_then(|(_, v)| v.parse::<u8>().ok())
                        .is_some_and(|age| age >= 2)
                {
                    return Some(pos);
                }
            }
        }
    }
    None
}

/// Returns true if the block beneath `pos` is a snow block or snow layer (`FoxPounceGoal` faceplant).
pub fn in_snow_at(blocks: &impl BlockGetter, pos: Vec3) -> bool {
    let bx = pos.x.floor() as i32;
    let by = pos.y.floor() as i32;
    let bz = pos.z.floor() as i32;
    [by, by - 1].into_iter().any(|y| {
        blocks
            .block_state(bx, y, bz)
            .and_then(ferrite_data::blocks::state)
            .is_some_and(|(name, _)| {
                matches!(
                    name,
                    "minecraft:snow" | "minecraft:snow_block" | "minecraft:powder_snow"
                )
            })
    })
}

fn reset_crouch(store: &mut EntityStore, key: EntityKey) {
    if let Some(state) = mob::state_mut(store, key) {
        state.ram_phase = PHASE_IDLE;
        state.special_timer = 0;
        state.fox_crouching = false;
    }
}

fn nearest_prey(
    store: &EntityStore,
    self_key: EntityKey,
    start: Vec3,
) -> Option<(EntityKey, Vec3)> {
    let max_sqr = PREY_RANGE * PREY_RANGE;
    store
        .keys()
        .iter()
        .copied()
        .filter(|&other| other != self_key)
        .filter_map(|other| {
            let state = mob::state(store, other)?;
            if state.is_dead() || !is_fox_prey(state.kind, state.age) {
                return None;
            }
            let pos = store.pos(other)?;
            let dx = pos.x - start.x;
            let dz = pos.z - start.z;
            let d2 = dx * dx + dz * dz;
            if d2 > max_sqr || (pos.y - start.y).abs() > 6.0 {
                return None;
            }
            Some((other, pos, d2))
        })
        .min_by(|a, b| a.2.total_cmp(&b.2))
        .map(|(k, p, _)| (k, p))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Rng;

    struct EmptyWorld;

    impl BlockGetter for EmptyWorld {
        fn block_state(&self, _x: i32, _y: i32, _z: i32) -> Option<u16> {
            Some(0)
        }
    }

    #[test]
    fn trusted_slots_fill_left_then_overwrite_the_right() {
        let a = Uuid::from_u128(1);
        let b = Uuid::from_u128(2);
        let c = Uuid::from_u128(3);
        let mut slots = [None; 2];
        insert_trusted(&mut slots, a);
        assert_eq!(slots, [Some(a), None]);
        insert_trusted(&mut slots, b);
        assert_eq!(slots, [Some(a), Some(b)]);
        insert_trusted(&mut slots, c);
        assert_eq!(slots, [Some(a), Some(c)]);
    }

    #[test]
    fn a_trusted_player_is_not_fled_from() {
        let mut store = EntityStore::default();
        let mut rng = Rng::new(9);
        let key = store.insert(mob::new_mob(
            MobKind::Fox,
            Vec3::new(0.5, 64.0, 0.5),
            &mut rng,
        ));
        let player = Uuid::from_u128(0xABCD);
        let players = [Target {
            uuid: player,
            pos: Vec3::new(3.5, 64.0, 0.5),
        }];
        assert!(matches!(
            tick_fox(
                &mut store,
                key,
                &EmptyWorld,
                &players,
                Vec3::new(0.5, 64.0, 0.5),
                true
            ),
            FoxStep::Flee { .. }
        ));
        assert!(add_trusted(&mut store, key, player));
        assert!(trusts(&store, key, player));
        assert_eq!(
            tick_fox(
                &mut store,
                key,
                &EmptyWorld,
                &players,
                Vec3::new(0.5, 64.0, 0.5),
                true
            ),
            FoxStep::Idle
        );
    }
}

/// `Fox$FoxSearchForItemsGoal` search radius.
pub const ITEM_SEARCH_RADIUS: f64 = 8.0;
/// `Fox$FoxSearchForItemsGoal` walks at 1.2.
pub const ITEM_SEARCH_SPEED: f64 = 1.2;
/// Distance at which an item entity is picked up by a mob (`Mob.getPickupReach`).
const PICKUP_REACH_SQR: f64 = 1.5 * 1.5;

/// `FoxSearchForItemsGoal`: an idle fox with an empty mouth heads for the nearest pickable item
/// within 8 blocks (1/10 chance per tick) and takes one from the stack on reaching it.
/// Returns the point to walk to.
pub fn search_items(
    store: &mut EntityStore,
    key: EntityKey,
    start: Vec3,
    rng: &mut crate::rng::Rng,
) -> Option<Vec3> {
    let state = mob::state(store, key)?;
    if state.equipment[usize::from(mob::MAIN_HAND)] != 0
        || state.target.is_some()
        || state.fox_crouching
        || rng.next_int(10) != 0
    {
        return None;
    }
    let mut best: Option<(f64, EntityKey, Vec3)> = None;
    for (&other, &pos) in store.keys().iter().zip(store.positions()) {
        let Some(item) = store.data(other).and_then(|d| d.item.as_ref()) else {
            continue;
        };
        if !item.can_mob_pickup || item.pickup_delay > 0 {
            continue;
        }
        let dx = (pos.x - start.x).abs();
        let dy = (pos.y - start.y).abs();
        let dz = (pos.z - start.z).abs();
        if dx > ITEM_SEARCH_RADIUS || dy > ITEM_SEARCH_RADIUS || dz > ITEM_SEARCH_RADIUS {
            continue;
        }
        let d = start.distance_to_sqr(pos);
        if best.is_none_or(|(b, _, _)| d < b) {
            best = Some((d, other, pos));
        }
    }
    let (d, item_key, pos) = best?;
    if d <= PICKUP_REACH_SQR {
        take_item(store, key, item_key);
    }
    Some(pos)
}

/// `Fox.pickUpItem`: the fox holds one item of the stack; the rest stays on the ground.
fn take_item(store: &mut EntityStore, fox: EntityKey, item_key: EntityKey) {
    let Some(data) = store.data_mut(item_key) else {
        return;
    };
    let mut stack = crate::item::stack(data);
    if stack.count <= 0 {
        return;
    }
    let Ok(id) = u16::try_from(stack.item_id) else {
        return;
    };
    stack.count -= 1;
    let emptied = stack.count <= 0;
    crate::item::set_stack(data, stack);
    if emptied && let Some(flags) = store.flags_mut(item_key) {
        flags.set(crate::store::Flags::REMOVED, true);
    }
    if let Some(state) = mob::state_mut(store, fox) {
        state.equipment[usize::from(mob::MAIN_HAND)] = id;
    }
}

/// `Fox$SeekShelterGoal` (a `FleeSunGoal`): a fox under open sky in daylight and outside a
/// village picks a covered spot within ±10 horizontal and ±3 vertical and runs there.
/// Thunder and the village check are not modelled.
pub fn seek_shelter(
    store: &mut EntityStore,
    key: EntityKey,
    blocks: &impl BlockGetter,
    start: Vec3,
    bright: bool,
    rng: &mut crate::rng::Rng,
) -> Option<[i32; 3]> {
    let state = mob::state(store, key)?;
    if state.target.is_some() {
        return None;
    }
    let here = [
        start.x.floor() as i32,
        start.y.floor() as i32,
        start.z.floor() as i32,
    ];
    if let Some(shade) = state.shade_pos {
        let close = (shade[0] - here[0]).abs() <= 1
            && (shade[1] - here[1]).abs() <= 1
            && (shade[2] - here[2]).abs() <= 1;
        if !close {
            return Some(shade);
        }
        if let Some(state) = mob::state_mut(store, key) {
            state.shade_pos = None;
        }
        return None;
    }
    if !bright || !crate::sun::sees_sky(blocks, here[0], here[1] + 1, here[2]) {
        return None;
    }
    for _ in 0..10 {
        let spot = [
            here[0] + rng.next_int(21) - 10,
            here[1] + rng.next_int(7) - 3,
            here[2] + rng.next_int(21) - 10,
        ];
        if !crate::sun::sees_sky(blocks, spot[0], spot[1] + 1, spot[2])
            && crate::path::start_node(blocks, spot) == Some(spot)
        {
            if let Some(state) = mob::state_mut(store, key) {
                state.shade_pos = Some(spot);
            }
            return Some(spot);
        }
    }
    None
}

#[cfg(test)]
mod goal_tests {
    use super::*;
    use crate::mob::new_mob;
    use crate::physics::tests::TestWorld;
    use crate::rng::Rng;

    fn fox_at(store: &mut EntityStore, x: f64) -> EntityKey {
        let mut rng = Rng::new(1);
        store.insert(new_mob(MobKind::Fox, Vec3::new(x, 64.0, 0.5), &mut rng))
    }

    fn drop_item(store: &mut EntityStore, x: f64, count: i32) -> EntityKey {
        let mut rng = Rng::new(2);
        let id = ferrite_item::item_id("minecraft:apple").unwrap();
        let mut rec = crate::item::new_item(
            Vec3::new(x, 64.0, 0.5),
            Vec3::default(),
            ferrite_protocol::packets::play::ItemStack {
                count,
                item_id: i32::from(id),
            },
            &mut rng,
        );
        if let Some(item) = rec.data.item.as_mut() {
            item.pickup_delay = 0;
        }
        store.insert(rec)
    }

    #[test]
    fn fox_walks_to_a_nearby_item_and_takes_one() {
        let mut store = EntityStore::default();
        let fox = fox_at(&mut store, 0.5);
        let item = drop_item(&mut store, 4.5, 3);
        let mut rng = Rng::new(3);
        let mut target = None;
        for _ in 0..200 {
            target = search_items(&mut store, fox, Vec3::new(0.5, 64.0, 0.5), &mut rng).or(target);
        }
        assert!(target.is_some_and(|t| (t.x - 4.5).abs() < 0.01));
        // Standing on the item takes exactly one.
        for _ in 0..200 {
            if search_items(&mut store, fox, Vec3::new(4.5, 64.0, 0.5), &mut rng).is_some() {
                break;
            }
        }
        assert_ne!(
            mob::state(&store, fox).unwrap().equipment[usize::from(mob::MAIN_HAND)],
            0
        );
        assert_eq!(crate::item::stack(store.data(item).unwrap()).count, 2);
    }

    #[test]
    fn fox_with_full_mouth_ignores_items() {
        let mut store = EntityStore::default();
        let fox = fox_at(&mut store, 0.5);
        drop_item(&mut store, 2.5, 1);
        mob::state_mut(&mut store, fox).unwrap().equipment[0] = 5;
        let mut rng = Rng::new(3);
        for _ in 0..200 {
            assert!(search_items(&mut store, fox, Vec3::new(0.5, 64.0, 0.5), &mut rng).is_none());
        }
    }

    #[test]
    fn sunlit_fox_seeks_cover_but_a_night_fox_does_not() {
        let mut world = TestWorld::flat(64);
        // A roof over x in 5..=9.
        for x in 5..=9 {
            for z in -3..=3 {
                world.blocks.insert(
                    (x, 67, z),
                    ferrite_data::blocks::default_state("stone").unwrap(),
                );
            }
        }
        let mut store = EntityStore::default();
        let fox = fox_at(&mut store, 0.5);
        let mut rng = Rng::new(4);
        let start = Vec3::new(0.5, 64.0, 0.5);
        assert!(seek_shelter(&mut store, fox, &world, start, false, &mut rng).is_none());
        let found =
            (0..100).find_map(|_| seek_shelter(&mut store, fox, &world, start, true, &mut rng));
        let spot = found.expect("covered spot within range");
        assert!(!crate::sun::sees_sky(&world, spot[0], spot[1] + 1, spot[2]));
    }
}
