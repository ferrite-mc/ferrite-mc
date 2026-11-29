//! Dolphin item play (vanilla 26.3 `Dolphin.pickUpItem`, `Dolphin$PlayWithItemsGoal`).
//!
//! A dolphin in water picks up a whole stack of a loose item that is in water and past its
//! pickup delay. `PlayWithItemsGoal` then drops it again at once: the stack is thrown forward
//! from just below eye height with a 40 tick pickup delay, so the dolphin can fetch it again.
//! The held item id lives in the main-hand slot and the stack size in `special_timer`.
//!
//! Not modelled: `DolphinSwimToTreasureGoal`, which needs the structure locator and the
//! `gotFish` state fed by raw fish.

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
