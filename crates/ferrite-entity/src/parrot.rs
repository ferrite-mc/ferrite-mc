//! Wild parrot flight (vanilla 26.3 `Parrot$ParrotWanderGoal`, `FollowMobGoal(1.0, 3.0, 7.0)`).
//!
//! An unowned parrot flies (no gravity while it has somewhere to go, like `FlyingMoveControl`):
//! - **Follow mob** (priority 3): within 7 blocks of another non-parrot mob it flies after it,
//!   hovering once closer than 3 blocks.
//! - **Wander** (priority 2): 1/120 per tick it picks an air position within 10 blocks
//!   horizontally and about 3 vertically above the ground and flies there at 1.0.
//!
//! The flight target lives in `MobState::fly_target`. Tamed parrots follow their owner through
//! the shared tame logic and do not use this module.

use crate::EntityKey;
use crate::mob::{self, MobKind};
use crate::physics::BlockGetter;
use crate::rng::Rng;
use crate::spawn::is_solid;
use crate::store::EntityStore;
use ferrite_math::Vec3;

/// `FollowMobGoal` stops closer than this and searches within `FOLLOW_MAX`.
pub const FOLLOW_MIN: f64 = 3.0;
pub const FOLLOW_MAX: f64 = 7.0;
/// `RandomStrollGoal` interval.
pub const WANDER_INTERVAL: i32 = 120;
const WANDER_RANGE: i32 = 10;
const REACHED_SQR: f64 = 1.5 * 1.5;
/// Vertical flight speed toward the target, blocks per tick.
pub const CLIMB_SPEED: f64 = 0.15;

/// The point a wild parrot flies to this tick, or `None` when it should rest.
pub fn flight_goal(
    store: &mut EntityStore,
    key: EntityKey,
    blocks: &impl BlockGetter,
    start: Vec3,
    rng: &mut Rng,
) -> Option<Vec3> {
    let state = mob::state(store, key)?;
    if state.kind != MobKind::Parrot || state.owner.is_some() || state.is_dead() {
        return None;
    }
    if let Some(at) = state.fly_target {
        let goal = Vec3::new(
            f64::from(at[0]) + 0.5,
            f64::from(at[1]) + 0.5,
            f64::from(at[2]) + 0.5,
        );
        if start.distance_to_sqr(goal) <= REACHED_SQR {
            if let Some(state) = mob::state_mut(store, key) {
                state.fly_target = None;
            }
            return None;
        }
        return Some(goal);
    }
    // `FollowMobGoal`: the nearest other (non-parrot) mob.
    let mut nearest: Option<(f64, Vec3)> = None;
    for (&other, &pos) in store.keys().iter().zip(store.positions()) {
        if other == key {
            continue;
        }
        let Some(s) = mob::state(store, other) else {
            continue;
        };
        if s.kind == MobKind::Parrot || s.is_dead() {
            continue;
        }
        let d = start.distance_to_sqr(pos);
        if d <= FOLLOW_MAX * FOLLOW_MAX && nearest.is_none_or(|(b, _)| d < b) {
            nearest = Some((d, pos));
        }
    }
    if let Some((d, pos)) = nearest {
        if d < FOLLOW_MIN * FOLLOW_MIN {
            return None;
        }
        return Some(pos);
    }
    // `ParrotWanderGoal`.
    if rng.next_int(WANDER_INTERVAL) != 0 {
        return None;
    }
    let base = [
        start.x.floor() as i32,
        start.y.floor() as i32,
        start.z.floor() as i32,
    ];
    for _ in 0..10 {
        let x = base[0] + rng.next_int(WANDER_RANGE * 2 + 1) - WANDER_RANGE;
        let z = base[2] + rng.next_int(WANDER_RANGE * 2 + 1) - WANDER_RANGE;
        let y = base[1] + rng.next_int(7) - 3;
        let open = |dy: i32| {
            blocks
                .block_state(x, y + dy, z)
                .is_some_and(|s| !is_solid(s))
        };
        let above_ground = (1..=3).any(|d| blocks.block_state(x, y - d, z).is_some_and(is_solid));
        if open(0) && open(1) && above_ground {
            if let Some(state) = mob::state_mut(store, key) {
                state.fly_target = Some([x, y, z]);
            }
            return Some(Vec3::new(
                f64::from(x) + 0.5,
                f64::from(y) + 0.5,
                f64::from(z) + 0.5,
            ));
        }
    }
    None
}

/// The vertical velocity of a flying parrot heading for `goal`.
pub fn climb(vel_y: f64, y: f64, goal_y: f64) -> f64 {
    let dy = goal_y - y;
    let _ = vel_y;
    (dy * 0.2).clamp(-CLIMB_SPEED, CLIMB_SPEED)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mob::new_mob;
    use crate::physics::tests::TestWorld;

    fn parrot() -> (EntityStore, EntityKey) {
        let mut store = EntityStore::default();
        let key = store.insert(new_mob(
            MobKind::Parrot,
            Vec3::new(0.5, 66.0, 0.5),
            &mut Rng::new(1),
        ));
        (store, key)
    }

    #[test]
    fn a_wild_parrot_eventually_picks_an_air_target_and_reaches_it() {
        let world = TestWorld::flat(64);
        let (mut store, key) = parrot();
        let mut rng = Rng::new(3);
        let start = Vec3::new(0.5, 66.0, 0.5);
        let mut goal = None;
        for _ in 0..2000 {
            goal = flight_goal(&mut store, key, &world, start, &mut rng);
            if goal.is_some() {
                break;
            }
        }
        let goal = goal.expect("1/120 per tick finds a target");
        assert!(goal.y > 64.0, "flies above the ground, got {}", goal.y);
        assert_eq!(flight_goal(&mut store, key, &world, goal, &mut rng), None);
        assert!(mob::state(&store, key).unwrap().fly_target.is_none());
    }

    #[test]
    fn a_parrot_follows_a_nearby_mob_until_three_blocks_away() {
        let world = TestWorld::flat(64);
        let (mut store, key) = parrot();
        store.insert(new_mob(
            MobKind::Cow,
            Vec3::new(6.5, 65.0, 0.5),
            &mut Rng::new(2),
        ));
        let mut rng = Rng::new(4);
        let start = Vec3::new(0.5, 66.0, 0.5);
        let goal = flight_goal(&mut store, key, &world, start, &mut rng).unwrap();
        assert!((goal.x - 6.5).abs() < 0.01);
        assert!(
            flight_goal(&mut store, key, &world, Vec3::new(4.5, 66.0, 0.5), &mut rng).is_none()
        );
    }

    #[test]
    fn owned_parrots_do_not_wander() {
        let world = TestWorld::flat(64);
        let (mut store, key) = parrot();
        mob::state_mut(&mut store, key).unwrap().owner = Some(uuid::Uuid::nil());
        let mut rng = Rng::new(3);
        for _ in 0..2000 {
            assert!(
                flight_goal(&mut store, key, &world, Vec3::new(0.5, 66.0, 0.5), &mut rng).is_none()
            );
        }
    }
}
