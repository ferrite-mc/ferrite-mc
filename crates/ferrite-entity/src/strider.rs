//! Strider riding and warped-fungus steering (vanilla `Strider` + `ItemBasedSteering`, 26.3).
//!
//! A saddled adult strider is steered by a warped fungus on a stick, like a pig with a carrot
//! on a stick: the boost flag is `Strider.DATA_BOOST_TIME` (metadata index 18) and the ridden
//! speed is the strider's movement speed scaled by `Strider.getRiddenSpeed`.

use crate::mob::{self, MobKind};
use crate::{EntityKey, EntityStore, EquipmentSlot};
use ferrite_math::Vec3;
use ferrite_protocol::packets::play::MetaValue;

/// `Strider.DATA_BOOST_TIME` (index 18 in 26.3).
pub const BOOST_TIME_INDEX: u8 = crate::metadata::strider::BOOST_TIME;
/// Shortest warped-fungus boost (`ItemBasedSteering.boost`).
pub const BOOST_TICKS_MIN: i32 = 140;
/// Longest warped-fungus boost (`ItemBasedSteering.boost`).
pub const BOOST_TICKS_MAX: i32 = 980;
/// Vanilla's fixed minimum boost length, kept for callers that do not roll a duration.
pub const BOOST_TICKS: i32 = BOOST_TICKS_MIN;

/// `ItemBasedSteering.boost`: a boost lasts `140..=980` ticks, rolled per use.
pub fn roll_boost_ticks(rng: &mut crate::Rng) -> i32 {
    BOOST_TICKS_MIN + rng.next_int(BOOST_TICKS_MAX - BOOST_TICKS_MIN + 1)
}
/// `Strider.getRiddenSpeed`: the movement speed is scaled by this while ridden.
pub const RIDDEN_SPEED_FACTOR: f64 = 0.55;
/// Extra speed while the boost is active.
pub const BOOST_MULTIPLIER: f64 = 1.2;

/// Syncs strider saddle equipment from `MobState`.
pub fn sync(store: &mut EntityStore, key: EntityKey) {
    if let Some(data) = store.data_mut(key)
        && let Some(state) = data.mob
        && state.kind == MobKind::Strider
    {
        let saddle = state
            .saddled
            .then(|| ferrite_item::ItemStack::from_name("minecraft:saddle"))
            .flatten();
        data.equipment.set(EquipmentSlot::Saddle, saddle);
    }
}

/// Computes horizontal steering velocity for a saddled strider given rider `yaw` (degrees) and
/// whether the warped-fungus boost is active.
pub fn steer_velocity(saddled: bool, yaw: f32, boost_active: bool) -> Vec3 {
    if !saddled {
        return Vec3::ZERO;
    }
    let rad = f64::from(yaw).to_radians();
    let base = MobKind::Strider.movement_speed() * RIDDEN_SPEED_FACTOR;
    let speed = if boost_active {
        base * BOOST_MULTIPLIER
    } else {
        base
    };
    Vec3::new(-rad.sin() * speed, 0.0, rad.cos() * speed)
}

/// Saddles or unsaddles a strider (`SaddleItem`). Returns `true` if the state changed.
pub fn set_saddled(store: &mut EntityStore, key: EntityKey, saddled: bool) -> bool {
    let Some(state) = mob::state_mut(store, key) else {
        return false;
    };
    if state.kind != MobKind::Strider || state.saddled == saddled {
        return false;
    }
    state.saddled = saddled;
    sync(store, key);
    if saddled && let Some(data) = store.data_mut(key) {
        data.equipment.set_guaranteed_drop(EquipmentSlot::Saddle);
    }
    true
}

/// Starts a warped-fungus boost on a strider.
pub fn boost(store: &mut EntityStore, key: EntityKey) -> bool {
    let Some(data) = store.data_mut(key) else {
        return false;
    };
    if data.mob.is_none_or(|state| state.kind != MobKind::Strider) {
        return false;
    }
    data.metadata
        .set(BOOST_TIME_INDEX, MetaValue::Int(BOOST_TICKS_MIN));
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Rng;

    #[test]
    fn a_saddled_strider_steers_and_boosts() {
        let mut store = EntityStore::default();
        let key = store.insert(mob::new_mob(
            MobKind::Strider,
            Vec3::new(0.5, 64.0, 0.5),
            &mut Rng::new(1),
        ));
        assert_eq!(steer_velocity(false, 0.0, false), Vec3::ZERO);
        assert!(set_saddled(&mut store, key, true));
        assert_eq!(
            store
                .data(key)
                .unwrap()
                .equipment
                .get(EquipmentSlot::Saddle)
                .and_then(|s| s.name()),
            Some("minecraft:saddle")
        );
        assert!(boost(&mut store, key));
        assert!(matches!(
            store.data(key).unwrap().metadata.get(BOOST_TIME_INDEX),
            Some(MetaValue::Int(BOOST_TICKS_MIN))
        ));
        let mut rng = Rng::new(7);
        let mut saw_long = false;
        for _ in 0..64 {
            let ticks = roll_boost_ticks(&mut rng);
            assert!(
                (BOOST_TICKS_MIN..=BOOST_TICKS_MAX).contains(&ticks),
                "{ticks}"
            );
            saw_long |= ticks > BOOST_TICKS_MIN;
        }
        assert!(saw_long, "the boost length is rolled per use");
        let normal = steer_velocity(true, 0.0, false);
        let boosted = steer_velocity(true, 0.0, true);
        assert!(normal.z > 0.0);
        assert!(boosted.z > normal.z);
    }
}

/// `Strider$StriderGoToLavaGoal` (a `MoveToBlockGoal`, range 8, vertical range 2): out of lava, a
/// strider looks for lava with open space above every 200..400 ticks and walks to it at 1.0.
/// The wanted block is kept in `shade_pos` and the search countdown in `special_cooldown`.
pub fn go_to_lava(
    store: &mut EntityStore,
    key: EntityKey,
    blocks: &impl crate::physics::BlockGetter,
    start: Vec3,
    in_lava: bool,
    rng: &mut crate::Rng,
) -> Option<Vec3> {
    let state = crate::mob::state(store, key)?;
    if in_lava {
        if let Some(state) = crate::mob::state_mut(store, key) {
            state.shade_pos = None;
        }
        return None;
    }
    let center = |at: [i32; 3]| {
        Vec3::new(
            f64::from(at[0]) + 0.5,
            f64::from(at[1]),
            f64::from(at[2]) + 0.5,
        )
    };
    if let Some(at) = state.shade_pos {
        // `MoveToBlockGoal.canContinueToUse`: give up once `tryTicks` passes `maxStayTicks`.
        if state.cat_stay == 0 {
            if let Some(state) = crate::mob::state_mut(store, key) {
                state.shade_pos = None;
            }
            return None;
        }
        if let Some(state) = crate::mob::state_mut(store, key) {
            state.cat_stay -= 1;
        }
        let goal = center(at);
        let dx = goal.x - start.x;
        let dz = goal.z - start.z;
        if dx * dx + dz * dz <= 1.0 && (goal.y - start.y).abs() <= 2.0 {
            if let Some(state) = crate::mob::state_mut(store, key) {
                state.shade_pos = None;
            }
            return None;
        }
        return Some(goal);
    }
    if state.special_cooldown > 0 {
        if let Some(state) = crate::mob::state_mut(store, key) {
            state.special_cooldown -= 1;
        }
        return None;
    }
    if let Some(state) = crate::mob::state_mut(store, key) {
        state.special_cooldown = 200 + rng.next_int(200) as u16;
    }
    let base = [
        start.x.floor() as i32,
        start.y.floor() as i32,
        start.z.floor() as i32,
    ];
    let is_lava = |at: [i32; 3]| {
        blocks.block_state(at[0], at[1], at[2]).is_some_and(|s| {
            matches!(
                ferrite_data::block_props::get(s).fluid,
                Some((
                    ferrite_data::block_props::FluidKind::Lava
                        | ferrite_data::block_props::FluidKind::FlowingLava,
                    _,
                    _
                ))
            )
        })
    };
    let mut best: Option<(i32, [i32; 3])> = None;
    for dy in -2..=2 {
        for dx in -8..=8 {
            for dz in -8..=8 {
                let at = [base[0] + dx, base[1] + dy, base[2] + dz];
                let above = [at[0], at[1] + 1, at[2]];
                let open = blocks
                    .block_state(above[0], above[1], above[2])
                    .is_some_and(|s| !crate::spawn::is_solid(s))
                    && !is_lava(above);
                if is_lava(at) && open {
                    let d = dx * dx + dy * dy + dz * dz;
                    if best.is_none_or(|(b, _)| d < b) {
                        best = Some((d, at));
                    }
                }
            }
        }
    }
    let (_, at) = best?;
    let bound = rng.next_int(1200) + 1200;
    let stay = (rng.next_int(bound) + 1200) as u16;
    if let Some(state) = crate::mob::state_mut(store, key) {
        state.shade_pos = Some(at);
        state.cat_stay = stay;
    }
    Some(center(at))
}

#[cfg(test)]
mod lava_tests {
    use super::*;
    use crate::mob::{MobKind, new_mob};
    use crate::physics::tests::TestWorld;

    #[test]
    fn strider_walks_to_nearby_lava_and_ignores_it_once_inside() {
        let mut world = TestWorld::flat(64);
        let lava = ferrite_data::blocks::default_state("lava").unwrap();
        world.blocks.insert((5, 63, 0), lava);
        let mut store = EntityStore::default();
        let mut rng = crate::Rng::new(1);
        let key = store.insert(new_mob(
            MobKind::Strider,
            Vec3::new(0.5, 64.0, 0.5),
            &mut rng,
        ));
        let start = Vec3::new(0.5, 64.0, 0.5);
        let mut goal = None;
        for _ in 0..500 {
            goal = go_to_lava(&mut store, key, &world, start, false, &mut rng).or(goal);
        }
        let goal = goal.expect("lava within 8 blocks is found within one search interval");
        assert!((goal.x - 5.5).abs() < 0.01);
        assert!(go_to_lava(&mut store, key, &world, goal, true, &mut rng).is_none());
        assert!(crate::mob::state(&store, key).unwrap().shade_pos.is_none());
    }

    #[test]
    fn a_strider_gives_up_on_unreachable_lava_after_its_stay_budget() {
        let mut world = TestWorld::flat(64);
        let lava = ferrite_data::blocks::default_state("lava").unwrap();
        world.blocks.insert((5, 63, 0), lava);
        let mut store = EntityStore::default();
        let mut rng = crate::Rng::new(3);
        let key = store.insert(new_mob(
            MobKind::Strider,
            Vec3::new(0.5, 64.0, 0.5),
            &mut rng,
        ));
        let start = Vec3::new(0.5, 64.0, 0.5);
        let mut chose = None;
        for tick in 0..600 {
            if go_to_lava(&mut store, key, &world, start, false, &mut rng).is_some()
                && chose.is_none()
            {
                chose = Some(tick);
            }
        }
        assert!(chose.is_some());
        // The strider never arrives (it stays at `start`); the goal ends within 3600 ticks.
        let mut dropped = false;
        for _ in 0..3700 {
            go_to_lava(&mut store, key, &world, start, false, &mut rng);
            if crate::mob::state(&store, key).unwrap().shade_pos.is_none() {
                dropped = true;
                break;
            }
        }
        assert!(dropped);
    }

    #[test]
    fn lava_out_of_range_is_not_a_goal() {
        let mut world = TestWorld::flat(64);
        let lava = ferrite_data::blocks::default_state("lava").unwrap();
        world.blocks.insert((20, 63, 0), lava);
        let mut store = EntityStore::default();
        let mut rng = crate::Rng::new(1);
        let key = store.insert(new_mob(
            MobKind::Strider,
            Vec3::new(0.5, 64.0, 0.5),
            &mut rng,
        ));
        for _ in 0..600 {
            assert!(
                go_to_lava(
                    &mut store,
                    key,
                    &world,
                    Vec3::new(0.5, 64.0, 0.5),
                    false,
                    &mut rng
                )
                .is_none()
            );
        }
    }
}
