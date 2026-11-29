//! Dolphin item play (vanilla 26.3 `Dolphin.pickUpItem`, `Dolphin$PlayWithItemsGoal`).
//!
//! A dolphin in water picks up a whole stack of a loose item that is in water and past its
//! pickup delay. `PlayWithItemsGoal` then drops it again at once: the stack is thrown forward
//! from just below eye height with a 40 tick pickup delay, so the dolphin can fetch it again.
//! The held item id lives in the main-hand slot and the stack size in `special_timer`.
//!
//! **Treasure** (`DolphinSwimToTreasureGoal`): a dolphin fed a fish (`gotFish`) with enough air
//! asks the region for the nearest `#minecraft:dolphin_located` structure within 50 chunks and
//! swims there at 1.3; arriving within 4 blocks (or finding nothing) clears `gotFish`.

use crate::EntityKey;
use crate::ai::MobEvent;
use crate::mob;
use crate::rng::Rng;
use crate::store::{EntityStore, Flags};
use crate::turtle::is_water_block;
use ferrite_math::Vec3;

/// `ItemGoal.drop`: pickup delay of a dropped item.
pub const DROP_PICKUP_DELAY: i32 = 40;
/// Mob pickup reach (`Mob.aiStep` inflates the box by 1 horizontally).
const PICKUP_REACH_SQR: f64 = 1.5 * 1.5;

/// `DolphinSwimToTreasureGoal` swim speed.
pub const TREASURE_SPEED: f64 = 1.3;
/// Distance at which the treasure counts as reached (`closerToCenterThan(.., 4.0)`).
const TREASURE_REACHED: f64 = 4.0;
/// The structure tag the goal searches (`StructureTags.DOLPHIN_LOCATED`).
pub const TREASURE_TAG: &str = "#minecraft:dolphin_located";
/// Search radius of `findNearestMapStructure`.
pub const TREASURE_SEARCH_CHUNKS: i32 = 50;

/// Sets the synched `GOT_FISH` flag.
pub fn set_got_fish(store: &mut EntityStore, key: EntityKey, got: bool) {
    if let Some(data) = store.data_mut(key) {
        data.metadata.set(
            crate::metadata::dolphin::GOT_FISH,
            ferrite_protocol::packets::play::MetaValue::Boolean(got),
        );
    }
}

/// Whether the dolphin was fed a fish and has not found its treasure yet.
pub fn got_fish(store: &EntityStore, key: EntityKey) -> bool {
    matches!(
        store
            .data(key)
            .and_then(|d| d.metadata.get(crate::metadata::dolphin::GOT_FISH)),
        Some(ferrite_protocol::packets::play::MetaValue::Boolean(true))
    )
}

/// Fed dolphins that still need a treasure search, with their positions.
pub fn needing_treasure(store: &EntityStore) -> Vec<(EntityKey, Vec3)> {
    store
        .keys()
        .iter()
        .zip(store.positions())
        .filter(|&(&key, _)| {
            got_fish(store, key)
                && mob::state(store, key).is_some_and(|s| {
                    s.kind == mob::MobKind::Dolphin && !s.is_dead() && s.treasure_pos.is_none()
                })
        })
        .map(|(&key, &pos)| (key, pos))
        .collect()
}

/// The point a fed dolphin swims to, ending the goal on arrival.
pub fn treasure_goal(store: &mut EntityStore, key: EntityKey, start: Vec3) -> Option<Vec3> {
    let pos = mob::state(store, key)?.treasure_pos?;
    let goal = Vec3::new(
        f64::from(pos[0]) + 0.5,
        f64::from(pos[1]) + 0.5,
        f64::from(pos[2]) + 0.5,
    );
    if start.distance_to_sqr(goal) <= TREASURE_REACHED * TREASURE_REACHED {
        if let Some(state) = mob::state_mut(store, key) {
            state.treasure_pos = None;
        }
        set_got_fish(store, key, false);
        return None;
    }
    Some(goal)
}

/// Runs one tick of the dolphin's item handling. Returns a throw event when it drops an item.
pub fn tick_dolphin_items(
    store: &mut EntityStore,
    key: EntityKey,
    start: Vec3,
    yaw_deg: f64,
    in_water: bool,
    blocks: &impl crate::physics::BlockGetter,
    rng: &mut Rng,
) -> Option<MobEvent> {
    let state = mob::state(store, key)?;
    let eye_height = f64::from(state.kind.props().eye_height);
    let slot = usize::from(mob::MAIN_HAND);
    let held = state.equipment[slot];
    if held != 0 {
        // `PlayWithItemsGoal.tick` -> `dropItem`: throw it forward.
        let count = i32::from(state.special_timer.max(1));
        if let Some(state) = mob::state_mut(store, key) {
            state.equipment[slot] = 0;
            state.special_timer = 0;
        }
        let yaw = yaw_deg.to_radians();
        let jitter = (f64::from(rng.next_f32()) - 0.5) * 0.04;
        return Some(MobEvent::ThrowItem {
            at: Vec3::new(start.x, start.y + eye_height - 0.3, start.z),
            velocity: Vec3::new(-yaw.sin() * 0.3 + jitter, 0.1, yaw.cos() * 0.3 + jitter),
            item_id: held,
            count,
            pickup_delay: DROP_PICKUP_DELAY,
        });
    }
    if !in_water {
        return None;
    }
    let mut best: Option<(f64, EntityKey)> = None;
    for (&other, &pos) in store.keys().iter().zip(store.positions()) {
        let Some(item) = store.data(other).and_then(|d| d.item.as_ref()) else {
            continue;
        };
        if !item.can_mob_pickup || item.pickup_delay > 0 {
            continue;
        }
        let d = start.distance_to_sqr(pos);
        if d > PICKUP_REACH_SQR
            || !is_water_block(
                blocks,
                [
                    pos.x.floor() as i32,
                    pos.y.floor() as i32,
                    pos.z.floor() as i32,
                ],
            )
        {
            continue;
        }
        if best.is_none_or(|(b, _)| d < b) {
            best = Some((d, other));
        }
    }
    let (_, item_key) = best?;
    let stack = crate::item::stack(store.data(item_key)?);
    let id = u16::try_from(stack.item_id).ok().filter(|&id| id != 0)?;
    if stack.count <= 0 {
        return None;
    }
    if let Some(flags) = store.flags_mut(item_key) {
        flags.set(Flags::REMOVED, true);
    }
    if let Some(state) = mob::state_mut(store, key) {
        state.equipment[slot] = id;
        state.special_timer = u16::try_from(stack.count).unwrap_or(u16::MAX);
    }
    None
}

#[cfg(test)]
mod treasure_tests {
    use super::*;
    use crate::mob::{MobKind, new_mob};

    #[test]
    fn fed_dolphin_swims_to_the_treasure_and_stops_within_four_blocks() {
        let mut store = EntityStore::default();
        let mut rng = Rng::new(1);
        let key = store.insert(new_mob(
            MobKind::Dolphin,
            Vec3::new(0.5, 64.0, 0.5),
            &mut rng,
        ));
        assert!(needing_treasure(&store).is_empty());
        set_got_fish(&mut store, key, true);
        assert_eq!(needing_treasure(&store).len(), 1);
        mob::state_mut(&mut store, key).unwrap().treasure_pos = Some([40, 60, 0]);
        assert!(needing_treasure(&store).is_empty());
        let goal = treasure_goal(&mut store, key, Vec3::new(0.5, 64.0, 0.5)).unwrap();
        assert!((goal.x - 40.5).abs() < 0.01);
        assert!(treasure_goal(&mut store, key, Vec3::new(38.5, 60.0, 0.5)).is_none());
        assert!(!got_fish(&store, key));
        assert!(mob::state(&store, key).unwrap().treasure_pos.is_none());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mob::{MobKind, new_mob};
    use crate::physics::tests::TestWorld;

    fn water() -> u16 {
        ferrite_data::blocks::default_state("water").unwrap()
    }

    fn setup(delay: i32) -> (EntityStore, EntityKey, TestWorld) {
        let mut world = TestWorld::flat(60);
        for y in 60..70 {
            for x in -3..=3 {
                for z in -3..=3 {
                    world.blocks.insert((x, y, z), water());
                }
            }
        }
        let mut store = EntityStore::default();
        let mut rng = Rng::new(1);
        let dolphin = store.insert(new_mob(
            MobKind::Dolphin,
            Vec3::new(0.5, 64.0, 0.5),
            &mut rng,
        ));
        let id = ferrite_item::item_id("minecraft:cod").unwrap();
        let mut rec = crate::item::new_item(
            Vec3::new(0.5, 64.0, 0.5),
            Vec3::default(),
            ferrite_protocol::packets::play::ItemStack {
                count: 3,
                item_id: i32::from(id),
            },
            &mut rng,
        );
        rec.data.item.as_mut().unwrap().pickup_delay = delay;
        store.insert(rec);
        (store, dolphin, world)
    }

    #[test]
    fn dolphin_picks_up_a_stack_then_throws_it_back_with_a_delay() {
        let (mut store, dolphin, world) = setup(0);
        let mut rng = Rng::new(2);
        let start = Vec3::new(0.5, 64.0, 0.5);
        assert!(
            tick_dolphin_items(&mut store, dolphin, start, 0.0, true, &world, &mut rng).is_none()
        );
        assert_ne!(mob::state(&store, dolphin).unwrap().equipment[0], 0);
        let ev = tick_dolphin_items(&mut store, dolphin, start, 0.0, true, &world, &mut rng);
        match ev {
            Some(MobEvent::ThrowItem {
                count,
                pickup_delay,
                ..
            }) => {
                assert_eq!(count, 3);
                assert_eq!(pickup_delay, DROP_PICKUP_DELAY);
            }
            other => panic!("expected a throw, got {other:?}"),
        }
        assert_eq!(mob::state(&store, dolphin).unwrap().equipment[0], 0);
    }

    #[test]
    fn dolphin_ignores_items_with_pickup_delay() {
        let (mut store, dolphin, world) = setup(20);
        let mut rng = Rng::new(2);
        let start = Vec3::new(0.5, 64.0, 0.5);
        tick_dolphin_items(&mut store, dolphin, start, 0.0, true, &world, &mut rng);
        assert_eq!(mob::state(&store, dolphin).unwrap().equipment[0], 0);
    }
}
