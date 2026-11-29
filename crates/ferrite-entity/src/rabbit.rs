//! Rabbit special behaviour (vanilla 26.3 `Rabbit`):
//!
//! - **Hop movement**: when moving on the ground, a rabbit hops in discrete intervals
//!   (`JUMP_DELAY_TICKS = 10`, or `PANIC_JUMP_DELAY_TICKS = 3` when panicking/fleeing) rather
//!   than sliding smoothly, applying vertical jump strength and a forward hop impulse.
//! - **Fleeing players**: flees players within `RABBIT_FLEE_RADIUS = 8.0` blocks at
//!   `FLEE_SPEED_MOD = 2.2` unless tempted.

use crate::EntityKey;
use crate::ai::Target;
use crate::mob::{self, MobKind};
use crate::store::EntityStore;
use ferrite_math::Vec3;

/// `Rabbit.JUMP_DELAY_TICKS` (10) and `PANIC_JUMP_DELAY_TICKS` (3).
pub const JUMP_DELAY_TICKS: u16 = 10;
pub const PANIC_JUMP_DELAY_TICKS: u16 = 3;
/// `Rabbit.FLEE_SPEED_MOD` (2.2) and flee radius (`8.0` blocks).
pub const FLEE_SPEED_MOD: f64 = 2.2;
pub const RABBIT_FLEE_RADIUS: f64 = 8.0;
/// Forward horizontal burst applied on each hop launch.
pub const HOP_HORIZONTAL_IMPULSE: f64 = 0.18;

/// `Rabbit.EVIL_TYPE`: the hostile Killer Bunny variant id (`99`).
pub const KILLER_BUNNY: u8 = 99;
/// Killer bunny melee damage (`8.0` on Normal/Hard, `8.0` base).
pub const KILLER_BUNNY_DAMAGE: f32 = 8.0;

/// Whether `state` represents the Killer Bunny (`Variant == 99`).
pub fn is_killer_bunny(state: &mob::MobState) -> bool {
    state.kind == MobKind::Rabbit && state.variant == Some(KILLER_BUNNY)
}

/// Finds a ripe or growing carrot crop near `start` (`Rabbit.RaidGardenGoal`).
pub fn find_carrot_crop(
    blocks: &impl crate::physics::BlockGetter,
    start: Vec3,
) -> Option<([i32; 3], u8)> {
    let bx = start.x.floor() as i32;
    let by = start.y.floor() as i32;
    let bz = start.z.floor() as i32;
    for dx in -1..=1 {
        for dy in -1..=1 {
            for dz in -1..=1 {
                let pos = [bx + dx, by + dy, bz + dz];
                if let Some(state) = blocks.block_state(pos[0], pos[1], pos[2])
                    && let Some((name, props)) = ferrite_data::blocks::state(state)
                    && name == "minecraft:carrots"
                    && let Some(age) = props
                        .iter()
                        .find(|(k, _)| *k == "age")
                        .and_then(|(_, v)| v.parse::<u8>().ok())
                    && age > 0
                {
                    return Some((pos, age - 1));
                }
            }
        }
    }
    None
}

/// Returns a flee direction away from the nearest player within `RABBIT_FLEE_RADIUS`, if any.
pub fn flee_player_direction(start: Vec3, players: &[Target]) -> Option<Vec3> {
    let nearest = players
        .iter()
        .filter(|p| {
            let dx = p.pos.x - start.x;
            let dz = p.pos.z - start.z;
            dx * dx + dz * dz <= RABBIT_FLEE_RADIUS * RABBIT_FLEE_RADIUS
                && (p.pos.y - start.y).abs() <= 4.0
        })
        .min_by(|a, b| {
            let da = (a.pos.x - start.x).powi(2) + (a.pos.z - start.z).powi(2);
            let db = (b.pos.x - start.x).powi(2) + (b.pos.z - start.z).powi(2);
            da.total_cmp(&db)
        })?;
    Some(Vec3::new(
        start.x - nearest.pos.x,
        0.0,
        start.z - nearest.pos.z,
    ))
}

/// `RabbitAvoidEntityGoal` for wolves (10 blocks) and monsters (4 blocks), both at 2.2.
pub const WOLF_AVOID_RADIUS: f64 = 10.0;
pub const MONSTER_AVOID_RADIUS: f64 = 4.0;

/// The direction away from the nearest wolf within 10 blocks or monster within 4 blocks.
pub fn flee_threat_direction(store: &EntityStore, key: EntityKey, start: Vec3) -> Option<Vec3> {
    let mut best: Option<(f64, Vec3)> = None;
    for (&other, &pos) in store.keys().iter().zip(store.positions()) {
        if other == key {
            continue;
        }
        let Some(state) = mob::state(store, other) else {
            continue;
        };
        if state.is_dead() {
            continue;
        }
        let radius = if state.kind == MobKind::Wolf {
            WOLF_AVOID_RADIUS
        } else if state.kind.is_hostile() {
            MONSTER_AVOID_RADIUS
        } else {
            continue;
        };
        let d = start.distance_to_sqr(pos);
        if d <= radius * radius && best.is_none_or(|(b, _)| d < b) {
            best = Some((d, pos));
        }
    }
    best.map(|(_, pos)| Vec3::new(start.x - pos.x, 0.0, start.z - pos.z))
}

/// Applies rabbit hop gating to `walking` and `vel` when `was_on_ground`.
///
/// When `walking` is `Some(yaw)` and the rabbit is on the ground:
/// - If `special_cooldown == 0`: triggers a hop (`vel.y = max(jump_strength)`, adds horizontal
///   burst along `yaw`), and sets `special_cooldown` to `PANIC_JUMP_DELAY_TICKS` (when panicking
///   or fleeing) or `JUMP_DELAY_TICKS`.
/// - Otherwise: decrements `special_cooldown` and returns `None` (pausing ground movement until
///   the next hop).
pub fn apply_hop(
    store: &mut EntityStore,
    key: EntityKey,
    walking: Option<f32>,
    was_on_ground: bool,
    urgent: bool,
    vel: &mut Vec3,
) -> Option<f32> {
    let yaw = walking?;
    if !was_on_ground {
        return Some(yaw);
    }
    let delay = mob::state(store, key).map_or(0, |s| s.special_cooldown);
    if delay > 0 {
        if let Some(state) = mob::state_mut(store, key) {
            state.special_cooldown = delay - 1;
        }
        return None;
    }
    let (sin, cos) = f64::from(yaw).to_radians().sin_cos();
    let boost = if urgent {
        HOP_HORIZONTAL_IMPULSE * 1.4
    } else {
        HOP_HORIZONTAL_IMPULSE
    };
    vel.x -= sin * boost;
    vel.z += cos * boost;
    vel.y = vel.y.max(MobKind::Rabbit.jump_strength());
    if let Some(state) = mob::state_mut(store, key) {
        state.special_cooldown = if urgent {
            PANIC_JUMP_DELAY_TICKS
        } else {
            JUMP_DELAY_TICKS
        };
    }
    Some(yaw)
}

#[cfg(test)]
mod avoid_tests {
    use super::*;
    use crate::mob::new_mob;
    use crate::rng::Rng;

    #[test]
    fn rabbits_flee_wolves_within_ten_and_monsters_within_four() {
        let mut store = EntityStore::default();
        let mut rng = Rng::new(1);
        let rabbit = store.insert(new_mob(
            MobKind::Rabbit,
            Vec3::new(0.5, 64.0, 0.5),
            &mut rng,
        ));
        let start = Vec3::new(0.5, 64.0, 0.5);
        assert!(flee_threat_direction(&store, rabbit, start).is_none());
        let wolf = store.insert(new_mob(MobKind::Wolf, Vec3::new(8.5, 64.0, 0.5), &mut rng));
        let away = flee_threat_direction(&store, rabbit, start).unwrap();
        assert!(away.x < 0.0, "runs west from a wolf in the east");
        store.set_pos(wolf, Vec3::new(12.5, 64.0, 0.5));
        assert!(flee_threat_direction(&store, rabbit, start).is_none());
        let zombie = store.insert(new_mob(
            MobKind::Zombie,
            Vec3::new(0.5, 64.0, 6.5),
            &mut rng,
        ));
        assert!(
            flee_threat_direction(&store, rabbit, start).is_none(),
            "6 blocks is too far"
        );
        store.set_pos(zombie, Vec3::new(0.5, 64.0, 3.5));
        assert!(flee_threat_direction(&store, rabbit, start).unwrap().z < 0.0);
    }
}
